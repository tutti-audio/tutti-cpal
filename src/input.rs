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

/// A device, such as a microphone or a line input, feeding sound into an audio graph.
///
/// Sound enters a graph through an *inlet*, a node from [`tutti_nodes_inlet`]. Creating an inlet
/// also gives an [`InletWriter`], and an `Input` takes that writer and pushes what the device
/// records into it, converted to the graph's number type. To play a graph, use
/// [`Output`](crate::Output).
///
/// Two kinds of inlet suit two cases:
///
/// * A [`FollowingInlet`](tutti_nodes_inlet::FollowingInlet) for a device with a clock of its
///   own, such as a USB microphone next to the built-in speakers. Two devices set to one rate
///   still run at slightly different speeds, and this inlet adjusts to the difference.
/// * An [`Inlet`](tutti_nodes_inlet::Inlet) for a device that shares the output's clock.
///
/// # Examples
///
/// Recording the first channel of the default microphone:
///
/// ```no_run
/// use tutti_cpal::cpal::traits::{DeviceTrait, HostTrait};
/// use tutti_cpal::tutti_graph::{ChannelMap, SampleRate, Samples};
/// use tutti_cpal::tutti_nodes_inlet::FollowingInlet;
/// use tutti_cpal::{Input, cpal};
///
/// fn main() -> Result<(), Box<dyn std::error::Error>> {
///     let host = cpal::default_host();
///     let microphone = host.default_input_device().ok_or("no input device")?;
///     let supported = microphone.default_input_config()?;
///     let rate = SampleRate::new(f64::from(supported.sample_rate())).ok_or("no sample rate")?;
///
///     // `inlet` is the node to add to a graph built for this rate. It takes one channel,
///     // buffers up to 8192 frames and aims to keep 2048 waiting.
///     let (inlet, writer, _readings) = FollowingInlet::<f32>::new(
///         ChannelMap::MONO,
///         Samples::new(8192),
///         rate,
///         Samples::new(2048),
///     );
///     let input = Input::open(
///         &microphone,
///         supported.config(),
///         supported.sample_format(),
///         &[0],
///         writer,
///     )?;
///     input.play()?;
///     Ok(())
/// }
/// ```
///
/// The `microphone` example goes on to play what it records.
///
/// # Frames that do not fit
///
/// The inlet buffers what has arrived and the graph has not yet read. A *frame* is one value for
/// every channel at one instant. Frames with no room in that buffer are dropped and counted in
/// [`InputStatus::dropped`]. Once the inlet's node is gone the writer refuses every frame, and
/// `dropped` does not count the frames that would have fitted in the buffer.
///
/// # Delay from microphone to speaker
///
/// Add up three readings and the graph's own latency (the delay its nodes add):
///
/// * [`InputStatus::latency`], from the device to this crate;
/// * the inlet's delay, which a following inlet reports as
///   [`lead`](tutti_nodes_inlet::FollowReadings::lead);
/// * [`Status::latency`](crate::Status::latency), from the graph to the speaker.
///
/// # Dropping it
///
/// Dropping an `Input` stops the stream and drops the writer on the dropping thread. It waits for
/// the backend as [dropping an `Output`](crate::Output#dropping-it) does, and past that the writer
/// stays with the backend. In a web page it does not wait.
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
    /// Creates a stream, not yet recording, that pushes what `device` records into `writer`.
    ///
    /// `config` and `format` are used as given; `device.default_input_config()` gives a pair that
    /// works. `channels` picks the device channels to record, counted from 0: `channels[0]` feeds
    /// the inlet's channel 0, and so on. One device channel may be picked more than once, so
    /// `&[0, 0]` feeds a mono microphone into both channels of a stereo inlet. Call
    /// [`play`](Self::play) to start.
    ///
    /// The stream's sample rate (frames per second) must be the rate the inlet was made for. Some
    /// backends resample internally, such as ALSA's `plug` devices, so a rate that a device lists
    /// does not show that its converter runs at that rate.
    ///
    /// The [type's example](Self#examples) shows a call.
    ///
    /// # Errors
    ///
    /// Every error gives the writer back, through [`OpenError::into_inner`]. Its
    /// [`kind`](OpenError::kind) is:
    ///
    /// * [`OpenErrorKind::Rate`] if `config.sample_rate` is not the inlet's rate.
    /// * [`OpenErrorKind::Width`] if `channels` does not have one entry for each inlet channel.
    /// * [`OpenErrorKind::Channel`] if `channels` names a channel the stream does not have.
    /// * [`OpenErrorKind::Format`] if this crate cannot read `format`.
    /// * [`OpenErrorKind::Stream`] if cpal could not build the stream.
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

    /// Starts or resumes recording.
    ///
    /// See [`pause`](Self::pause) for an example.
    ///
    /// # Errors
    ///
    /// Returns cpal's error if the backend cannot start the stream.
    pub fn play(&self) -> Result<(), cpal::Error> {
        self.stream.play()
    }

    /// Pauses recording; [`play`](Self::play) resumes it.
    ///
    /// # Errors
    ///
    /// Returns cpal's error if the backend cannot pause the stream; some backends cannot pause.
    ///
    /// # Examples
    ///
    /// Stopping for a moment and going on, with the same stream:
    ///
    /// ```no_run
    /// use std::{thread, time::Duration};
    /// use tutti_cpal::{Input, cpal};
    ///
    /// fn take_a_break(input: &Input<f32>) -> Result<(), cpal::Error> {
    ///     input.pause()?;
    ///     thread::sleep(Duration::from_secs(1));
    ///     input.play()
    /// }
    /// ```
    pub fn pause(&self) -> Result<(), cpal::Error> {
        self.stream.pause()
    }

    /// Returns the counts and timings of the stream so far.
    ///
    /// It never waits for the callback. If the callback is writing during every attempt to read,
    /// the call returns what the previous call read, so a reading is never older than that one.
    /// [`InputStatus`] has an example.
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

    /// Returns the next thing the stream reported, or `None` when there is nothing to read.
    ///
    /// The order and the kinds of event are those of
    /// [`Output::next_event`](crate::Output::next_event).
    #[must_use]
    pub fn next_event(&self) -> Option<Event> {
        self.events.next_event()
    }

    /// Returns `true` once the stream can report nothing more, as
    /// [`Output::is_closed`](crate::Output::is_closed) does.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.events.is_closed()
    }

    /// Returns the stream set to notify `notifier` when there is something to read.
    ///
    /// It works as [`Output::with_notify`](crate::Output::with_notify) does, which has an example:
    /// the notifier is notified when the stream reports an event, when it
    /// [closes](Self::is_closed), and once during this call, for anything reported earlier. Several
    /// reports can arrive as one wake-up, so read until [`next_event`](Self::next_event) returns
    /// `None` each time. An [xrun](crate::InputStatus::xruns) is only counted and does not notify.
    ///
    /// # Panics
    ///
    /// Panics if the stream already has a notifier.
    #[must_use]
    pub fn with_notify(self, notifier: Notifier) -> Self {
        self.events.notify_with(notifier);
        self
    }

    /// Stops the stream and returns the writer, so that another stream can be opened with it.
    ///
    /// It waits for the backend as [dropping an `Output`](crate::Output#dropping-it) does.
    ///
    /// # Errors
    ///
    /// * [`StopError::Panicked`] if the callback panicked. The writer is dropped here.
    /// * [`StopError::NotReturned`] if the backend still has the callback when the wait ends. The
    ///   writer stays with the backend. This is what happens in a web page with cpal's WebAudio
    ///   backend.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use tutti_cpal::{Input, StopError};
    /// use tutti_cpal::tutti_nodes_inlet::InletWriter;
    ///
    /// fn close(input: Input<f32>) -> Result<InletWriter<f32>, StopError> {
    ///     input.stop()
    /// }
    /// ```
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
