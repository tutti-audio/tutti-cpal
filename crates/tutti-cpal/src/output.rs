//! A graph playing on an output device.

use crate::events::{self, Events, Report};
use crate::format::{DeviceSample, WithSample, with_format};
use crate::guard::Guard;
use crate::home::{self, Home, Lodging};
use crate::routing::Connection;
use crate::status::{self, Readings, Status, Tally};
use crate::{Event, OpenError, OpenErrorKind, Routing, StopError};
use cpal::traits::{DeviceTrait, StreamTrait};
use std::time::Duration;
use tutti_buffers::Sample;
use tutti_graph::{Float, RenderMode, Renderer, Samples};
use tutti_rt_notify::Notifier;
use tutti_rt_scope::RealtimeScope;
use web_time::Instant;

/// A graph playing on an output device. Dropping it stops the stream and frees the renderer on
/// the dropping thread.
///
/// The drop waits for the backend to end its thread and drop the stream's callback, which some
/// devices take seconds over, for at most five seconds. Past that the renderer stays with the
/// backend, which frees it on its own thread if it drops the callback later; until it does, a
/// drop of the [`Graph`](tutti_graph::Graph) waits for its workers. On the web a drop does not
/// wait, and cpal's WebAudio backend keeps the callback of a closed stream, and the renderer
/// with it.
///
/// The stream's callback renders the graph straight into the device's buffer, however long it
/// is: the renderer cuts it into blocks of at most the graph's largest. Each callback first
/// writes the format's silence over the whole buffer, then the connected channels. Integer
/// formats are scaled, rounded half to even and clipped, as
/// [`Sample`](tutti_buffers::Sample) states; no dither is added.
pub struct Output<F: Float> {
    // First: the stream's callback goes before the channels it sends through.
    stream: cpal::Stream,
    // The renderer comes back here, and is freed with `Output`.
    home: Home<Render<F>>,
    readings: Readings,
    events: Events,
}

impl<F: Float> core::fmt::Debug for Output<F> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Output").finish_non_exhaustive()
    }
}

impl<F: Float> Output<F> {
    /// Builds a stopped stream that renders `renderer` into `device`, with `config` and
    /// `format` as given, playing the graph's outputs as `routing` says.
    ///
    /// [`BufferSize::Fixed(512)`](cpal::BufferSize::Fixed) is a good `config.buffer_size` where
    /// the device takes it: cpal's default can be very long.
    ///
    /// # Errors
    ///
    /// The renderer back, with the reason: it was prepared for offline rendering, the rate is
    /// not the graph's, `routing` names a channel the stream does not have or one twice, the
    /// format is not supported, or cpal refused the stream.
    pub fn open(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        format: cpal::SampleFormat,
        routing: Routing,
        renderer: Renderer<F>,
    ) -> Result<Self, OpenError<Renderer<F>>> {
        let graph = renderer.config();
        if graph.mode() == RenderMode::Offline {
            return Err(OpenError::new(OpenErrorKind::Offline, renderer));
        }
        let rate = graph.sample_rate();
        if f64::from(config.sample_rate) != rate.get() {
            let kind = OpenErrorKind::Rate {
                device: config.sample_rate,
                graph: rate,
            };
            return Err(OpenError::new(kind, renderer));
        }
        let connections = match routing.resolve(config.channels) {
            Ok(connections) => connections,
            Err(kind) => return Err(OpenError::new(kind, renderer)),
        };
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
            Ok(Err(error)) => {
                return Err(OpenError::new(OpenErrorKind::Stream(error), renderer));
            }
            Err(_) => return Err(OpenError::new(OpenErrorKind::Format(format), renderer)),
        };
        // What a callback is expected to ask for, until one has.
        let buffer = match (stream.buffer_size(), config.buffer_size) {
            (Ok(frames), _) | (Err(_), cpal::BufferSize::Fixed(frames)) => frames as usize,
            (Err(_), cpal::BufferSize::Default) => graph.max_block().samples().get(),
        };
        let (tally, readings) = status::tally(rate, renderer.frames_rendered(), buffer);
        let render = Render {
            renderer,
            connections,
            width: usize::from(config.channels),
            tally,
            guard: Guard::new(),
        };
        if let Err(render) = home.send(render) {
            // A backend that took the callback and dropped it has no stream to speak of.
            let error = cpal::Error::new(cpal::ErrorKind::StreamInvalidated);
            return Err(OpenError::new(
                OpenErrorKind::Stream(error),
                render.renderer,
            ));
        }
        Ok(Self {
            stream,
            home,
            readings,
            events,
        })
    }

    /// What the callback has counted so far. Never waits: if the callback writes during every one
    /// of its attempts to read, a call returns what the call before it read, so a reading is
    /// never older than that.
    #[must_use]
    pub fn status(&self) -> Status {
        let stream_now =
            Duration::from_nanos(u64::try_from(self.stream.now().as_nanos()).unwrap_or(u64::MAX));
        let mut status = self.readings.read(stream_now, Instant::now());
        status.xruns = self.events.xruns();
        status.events_lost = self.events.events_lost();
        status
    }

    /// What the stream reported next: a panic of the callback, the loss of the stream, or the
    /// oldest notice; `None` when there is nothing to read. Never waits.
    #[must_use]
    pub fn next_event(&self) -> Option<Event> {
        self.events.next_event()
    }

    /// Whether the stream reports nothing more, because the backend has dropped its callbacks.
    /// What it reported before is still there to read: ask this first, then read the events.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.events.is_closed()
    }

    /// The stream, which from here on notifies `notifier` when it reports something and when it
    /// [closes](Self::is_closed), for an app that would rather be woken than ask regularly. It is
    /// notified once at the start too, for what was reported before.
    ///
    /// Several reports can be one wake-up, so call [`next_event`](Self::next_event) until it is
    /// `None` each time. An [xrun](crate::Status::xruns) is counted and does not notify.
    ///
    /// # Panics
    ///
    /// If the stream has a notifier already.
    #[must_use]
    pub fn with_notify(self, notifier: Notifier) -> Self {
        self.events.notify_with(notifier);
        self
    }

    /// Stops the stream and returns the renderer, to open the next one with.
    ///
    /// It waits for the backend to end its thread and drop the stream's callback, which some
    /// devices take seconds over, for at most five seconds. On the web it does not wait.
    ///
    /// # Errors
    ///
    /// [`StopError::Panicked`] if the callback panicked, and the renderer is dropped here.
    /// [`StopError::NotReturned`] if the backend has not dropped the callback when the wait
    /// ends: the renderer stays with the backend, as on a drop of `Output`. cpal's WebAudio
    /// backend keeps the callback, so this is what `stop` returns on the web.
    pub fn stop(self) -> Result<Renderer<F>, StopError> {
        let Self {
            stream, mut home, ..
        } = self;
        drop(stream);
        let render = home.take().ok_or(StopError::NotReturned)?;
        if render.guard.is_blown() {
            return Err(StopError::Panicked);
        }
        Ok(render.renderer)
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
}

/// What the callback renders with.
struct Render<F: Float> {
    renderer: Renderer<F>,
    connections: Vec<Connection>,
    /// Device channels in a frame.
    width: usize,
    tally: Tally,
    guard: Guard,
}

impl<F: Float> Render<F> {
    /// Renders into `data`, which is silent, unless an earlier call panicked.
    fn render<D: DeviceSample>(
        &mut self,
        data: &mut [D],
        info: &cpal::OutputCallbackInfo,
        report: &Report,
    ) {
        let began = Instant::now();
        let Self {
            renderer,
            connections,
            width,
            tally,
            guard,
        } = self;
        let width = (*width).max(1);
        let frames = data.len() / width;
        let at = info.timestamp();
        // A playback time before the callback's own is no time.
        let timing = at
            .playback
            .checked_duration_since(at.callback)
            .map(|latency| {
                let playback = at.playback.as_nanos();
                let playback = Duration::from_nanos(u64::try_from(playback).unwrap_or(u64::MAX));
                (latency, playback)
            });
        // Before anything renders, so that a reading never names a frame already claimed.
        tally.start(renderer.frames_rendered(), frames, timing);
        let (mut clipped, mut unrouted) = (0, 0);
        guard.run(data, D::silence(), report, |data| {
            let largest = renderer.config().max_block().samples().get();
            // Blocks in which every connection found its channel.
            let mut complete = 0;
            let (mut block_at, mut found) = (None, 0);
            renderer.render(Samples::new(frames), |offset, key, planes| {
                if block_at != Some(offset) {
                    (block_at, found) = (Some(offset), 0);
                }
                let block = &mut data[offset.get() * width..];
                for connection in connections.iter().filter(|c| c.key == key) {
                    let Some(plane) = planes.get_plane(connection.from) else {
                        continue;
                    };
                    found += 1;
                    if found == connections.len() {
                        complete += 1;
                    }
                    let mut slots = block
                        .iter_mut()
                        .skip(usize::from(connection.to))
                        .step_by(width);
                    // A chunk at a time: converting one costs a fraction of converting it
                    // value by value, which shows at many channels.
                    for values in plane.chunks(CHUNK) {
                        let mut converted = [<D::Tutti as Sample>::SILENCE; CHUNK];
                        let converted = &mut converted[..values.len()];
                        // The two slices are as long as each other, so this does not fail.
                        clipped += tutti_buffers::convert(values, converted).unwrap_or(0);
                        for (&value, slot) in converted.iter().zip(&mut slots) {
                            *slot = D::from_tutti(value);
                        }
                    }
                }
            });
            unrouted = if connections.is_empty() {
                0
            } else {
                frames.div_ceil(largest) as u64 - complete
            };
        });
        tally.finish(frames, began.elapsed(), clipped, unrouted);
    }
}

/// The values converted at once.
const CHUNK: usize = 64;

/// Builds the stream with the callback for one device format.
struct Build<'a, F: Float> {
    device: &'a cpal::Device,
    config: cpal::StreamConfig,
    lodging: Lodging<Render<F>>,
    report: Report,
}

impl<F: Float> WithSample for Build<'_, F> {
    type Output = Result<cpal::Stream, cpal::Error>;

    fn with<D: DeviceSample>(self) -> Self::Output {
        let mut lodging = self.lodging;
        let report = self.report;
        let errors = report.clone();
        self.device.build_output_stream::<D, _, _>(
            self.config,
            move |data: &mut [D], info: &cpal::OutputCallbackInfo| {
                let _scope = RealtimeScope::enter();
                data.fill(D::silence());
                if let Some(render) = lodging.get() {
                    render.render(data, info, &report);
                }
            },
            move |error| errors.error(error),
            None,
        )
    }
}
