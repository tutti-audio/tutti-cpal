//! A device feeding an inlet of the graph.

use crate::events::{self, Events, Report};
use crate::format::{DeviceSample, WithSample, with_format};
use crate::guard::Guard;
use crate::home::{self, Home, Lodging};
use crate::status::{self, InputCounts, InputStatus, InputTally, Readings};
use crate::{Event, OpenError, OpenErrorKind, StopError};
use cpal::traits::{DeviceTrait, StreamTrait};
use std::time::Duration;
use tutti_buffers::{Interleaved, Sample};
use tutti_graph::Float;
use tutti_nodes_inlet::InletWriter;
use tutti_rt_notify::Notifier;
use tutti_rt_scope::RealtimeScope;
use web_time::Instant;

/// The frames converted and pushed at once.
const CHUNK: usize = 256;

/// A device feeding an inlet of the graph. Dropping it stops the stream and drops the writer on
/// the dropping thread.
///
/// The stream's callback converts the chosen device channels to the graph's float and pushes
/// them into the inlet's ring. Frames the ring has no room for are dropped and counted; once
/// the inlet's node is gone the writer refuses every frame. A microphone has a clock of its own, so it goes
/// into a [`FollowingInlet`](tutti_nodes_inlet::FollowingInlet), which follows it; a
/// [`Inlet`](tutti_nodes_inlet::Inlet) suits a device that shares the output's clock.
///
/// The delay from a microphone to the graph's output is three readings: this input's
/// [`InputStatus::latency`], the inlet's (a following inlet's
/// [`lead`](tutti_nodes_inlet::FollowReadings::lead)) and the output's
/// [`Status::latency`](crate::Status::latency), with the graph's own latency between.
///
/// The drop waits for the backend as [`Output`](crate::Output)'s does, for at most five
/// seconds, and past that the writer stays with the backend. On the web it does not wait.
pub struct Input<F: Float> {
    // First: the stream's callback goes before the channels it sends through.
    stream: cpal::Stream,
    home: Home<Capture<F>>,
    readings: Readings<InputCounts>,
    events: Events,
    /// The frames the writer had accepted when the stream took it.
    before: u64,
}

impl<F: Float> core::fmt::Debug for Input<F> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Input").finish_non_exhaustive()
    }
}

impl<F: Float> Input<F> {
    /// Builds a stopped capture stream on `device`, with `config` and `format` as given, that
    /// pushes the device channels `channels`, counted from 0, into `writer`: `channels[0]` is
    /// the inlet's channel 0. A device channel may be taken more than once.
    ///
    /// Some backends resample inside, such as ALSA's `plug` devices, so a rate a device lists
    /// does not show that its converter runs at it.
    ///
    /// # Errors
    ///
    /// The writer back, with the reason: the rate is not the writer's, `channels` is not as
    /// long as the inlet is wide or names a channel the stream does not have, the format is not
    /// supported, or cpal refused the stream.
    pub fn open(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        format: cpal::SampleFormat,
        channels: &[u16],
        writer: InletWriter<F>,
    ) -> Result<Self, OpenError<InletWriter<F>>> {
        let rate = writer.sample_rate();
        let inlet = writer.map().channels().count();
        let refusal = if f64::from(config.sample_rate) != rate.get() {
            Some(OpenErrorKind::Rate {
                device: config.sample_rate,
                graph: rate,
            })
        } else if channels.len() != inlet {
            Some(OpenErrorKind::Width {
                given: channels.len(),
                inlet,
            })
        } else {
            channels
                .iter()
                .find(|&&channel| channel >= config.channels)
                .map(|&channel| OpenErrorKind::Channel {
                    channel,
                    width: config.channels,
                })
        };
        if let Some(kind) = refusal {
            return Err(OpenError::new(kind, writer));
        }
        let (mut home, lodging) = home::channel();
        let (report, events) = events::channel();
        let build = Build {
            device,
            config,
            lodging,
            report,
        };
        let stream = match with_format(format, build) {
            Ok(Ok(stream)) => stream,
            Ok(Err(error)) => return Err(OpenError::new(OpenErrorKind::Stream(error), writer)),
            Err(_) => return Err(OpenError::new(OpenErrorKind::Format(format), writer)),
        };
        let (tally, readings) = status::input_tally(rate);
        let before = writer.accepted();
        let capture = Capture {
            writer,
            channels: channels.to_vec(),
            width: usize::from(config.channels),
            chunk: vec![F::SILENCE; CHUNK * inlet],
            tally,
            guard: Guard::new(),
        };
        if let Err(capture) = home.send(capture) {
            let error = cpal::Error::new(cpal::ErrorKind::StreamInvalidated);
            return Err(OpenError::new(OpenErrorKind::Stream(error), capture.writer));
        }
        Ok(Self {
            stream,
            home,
            readings,
            events,
            before,
        })
    }

    /// Starts or resumes the callback.
    ///
    /// # Errors
    ///
    /// cpal's, when the backend cannot start the stream.
    pub fn play(&self) -> Result<(), cpal::Error> {
        self.stream.play()
    }

    /// Pauses the callback.
    ///
    /// # Errors
    ///
    /// cpal's; some backends cannot pause.
    pub fn pause(&self) -> Result<(), cpal::Error> {
        self.stream.pause()
    }

    /// What the callback has counted so far. Never waits: if the callback writes during every one
    /// of its attempts to read, a call returns what the call before it read, so a reading is
    /// never older than that.
    #[must_use]
    pub fn status(&self) -> InputStatus {
        let stream_now =
            Duration::from_nanos(u64::try_from(self.stream.now().as_nanos()).unwrap_or(u64::MAX));
        let mut status = self.readings.read(stream_now, Instant::now());
        status.xruns = self.events.xruns();
        status.events_lost = self.events.events_lost();
        status.before = self.before;
        status
    }

    /// What the stream reported next, as [`Output::next_event`](crate::Output::next_event).
    #[must_use]
    pub fn next_event(&self) -> Option<Event> {
        self.events.next_event()
    }

    /// Whether the stream reports nothing more, as [`Output::is_closed`](crate::Output::is_closed).
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.events.is_closed()
    }

    /// The stream, which from here on notifies `notifier` when it reports something and when it
    /// [closes](Self::is_closed), for an app that would rather be woken than ask regularly. It is
    /// notified once at the start too, for what was reported before.
    ///
    /// Several reports can be one wake-up, so call [`next_event`](Self::next_event) until it is
    /// `None` each time. An [xrun](crate::InputStatus::xruns) is counted and does not notify.
    ///
    /// # Panics
    ///
    /// If the stream has a notifier already.
    #[must_use]
    pub fn with_notify(self, notifier: Notifier) -> Self {
        self.events.notify_with(notifier);
        self
    }

    /// Stops the stream and returns the writer, to open the next one with.
    ///
    /// It waits for the backend as [`Output::stop`](crate::Output::stop) does.
    ///
    /// # Errors
    ///
    /// [`StopError::Panicked`] if the callback panicked, and the writer is dropped here.
    /// [`StopError::NotReturned`] if the backend has not dropped the callback when the wait
    /// ends, and the writer stays with the backend; on the web, with cpal's WebAudio backend.
    pub fn stop(self) -> Result<InletWriter<F>, StopError> {
        let Self {
            stream, mut home, ..
        } = self;
        drop(stream);
        let capture = home.take().ok_or(StopError::NotReturned)?;
        if capture.guard.is_blown() {
            return Err(StopError::Panicked);
        }
        Ok(capture.writer)
    }
}

/// What the callback captures with.
struct Capture<F: Float> {
    writer: InletWriter<F>,
    /// The device channel of each inlet channel.
    channels: Vec<u16>,
    /// Device channels in a frame.
    width: usize,
    /// [`CHUNK`] frames of the inlet's width, interleaved.
    chunk: Vec<F>,
    tally: InputTally,
    guard: Guard,
}

impl<F: Float> Capture<F> {
    fn capture<D: DeviceSample>(
        &mut self,
        data: &[D],
        info: &cpal::InputCallbackInfo,
        report: &Report,
    ) {
        let began = Instant::now();
        let Self {
            writer,
            channels,
            width,
            chunk,
            tally,
            guard,
        } = self;
        let width = (*width).max(1);
        let at = info.timestamp();
        // A capture time after the callback's own is no time.
        let timing = at
            .callback
            .checked_duration_since(at.capture)
            .map(|latency| {
                let capture = at.capture.as_nanos();
                let capture = Duration::from_nanos(u64::try_from(capture).unwrap_or(u64::MAX));
                (latency, capture)
            });
        tally.start(data.len() / width, timing);

        let mut dropped = 0;
        guard.run(chunk, F::SILENCE, report, |chunk| {
            let inlet = writer.map().channels();
            for frames in data.chunks(CHUNK * width) {
                let mut count = 0;
                for (to, from) in chunk
                    .chunks_mut(inlet.count())
                    .zip(frames.chunks_exact(width))
                {
                    for (sample, &channel) in to.iter_mut().zip(channels.iter()) {
                        *sample = from[usize::from(channel)].to_tutti().convert_to::<F>();
                    }
                    count += 1;
                }
                // What fits, the oldest first; the ring takes whole pushes only.
                let fits = count.min(writer.remaining_capacity().get());
                dropped += (count - fits) as u64;
                let Ok(view) = Interleaved::new(&chunk[..fits * inlet.count()], inlet) else {
                    continue;
                };
                // There is room for the view, so it is refused only once the node is gone,
                // and then there is nothing to do with it.
                let _ = writer.push(view);
            }
        });
        tally.finish(began.elapsed(), dropped);
    }
}

/// Builds the stream with the callback for one device format.
struct Build<'a, F: Float> {
    device: &'a cpal::Device,
    config: cpal::StreamConfig,
    lodging: Lodging<Capture<F>>,
    report: Report,
}

impl<F: Float> WithSample for Build<'_, F> {
    type Output = Result<cpal::Stream, cpal::Error>;

    fn with<D: DeviceSample>(self) -> Self::Output {
        let mut lodging = self.lodging;
        let report = self.report;
        let errors = report.clone();
        self.device.build_input_stream::<D, _, _>(
            self.config,
            move |data: &[D], info: &cpal::InputCallbackInfo| {
                let _scope = RealtimeScope::enter();
                if let Some(capture) = lodging.get() {
                    capture.capture(data, info, &report);
                }
            },
            move |error| errors.error(error),
            None,
        )
    }
}
