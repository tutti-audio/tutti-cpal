//! What a callback has counted, read from the control side as one reading.

use bytemuck::{Pod, Zeroable};
use std::cell::Cell;
use std::time::Duration;
use tutti_graph::{Frame, SampleRate, Samples};
use tutti_rt_seqlock::{SeqLockReader, SeqLockWriter};
use web_time::Instant;

/// Counts and timings of an output stream, from [`Output::status`](crate::Output::status).
///
/// Use it to show how hard the computer is working, to see whether sound is being lost, and to
/// line other things up with what is heard. A *frame* is one value for every channel at one
/// instant. A callback is one request from the device for a stretch of sound.
///
/// Counts run since [`open`](crate::Output::open) and are never reset, so subtract two readings
/// to get the figure for the time between them.
///
/// # Examples
///
/// ```no_run
/// use tutti_audio_device::Output;
///
/// fn report(output: &Output<f32>) {
///     let status = output.status();
///     println!(
///         "busiest callback used {:.0}% of its time, {} were too slow",
///         status.peak_load * 100.0,
///         status.over_budget,
///     );
/// }
/// ```
///
/// # When each figure is updated
///
/// `callbacks`, `frames`, `next_frame`, the callback sizes and the times come from the newest
/// callback as it starts. `busy`, `peak_load`, `over_budget`, `clipped` and `unrouted` are added
/// to as a callback ends. `xruns` and `events_lost` are counted when the backend reports them.
///
/// # Frame numbers
///
/// Frames are the graph's. In a stream that [resamples](crate::Output::open_resampled), they are
/// not as many as the device's, and two callbacks of one length can differ by one frame:
/// [`max_callback`](Self::max_callback) is then the longer one.
///
/// [`Frame`] numbers count the frames the graph has rendered, from the start of its renderer, so
/// they carry on across a [`stop`](crate::Output::stop) and a new stream. What a callback renders
/// before the graph's first [`commit`](tutti_graph::Graph::commit) reaches it is not counted. Until
/// that commit arrives, [`next_frame`](Self::next_frame) and [`rendered`](Self::rendered) still
/// read the newest callback's length past the count.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Status {
    /// The number of callbacks started.
    pub callbacks: u64,
    /// The number of frames those callbacks asked for.
    pub frames: u64,
    /// The number of the first frame after the newest callback's. Nothing from it on is rendered.
    pub next_frame: Frame,
    /// The number of the first frame after the last callback that has ended.
    ///
    /// The whole graph has rendered every frame before it. If you drive a transport (the graph's
    /// play position and tempo), this is the value to give its `advance` method.
    pub rendered: Frame,
    /// The fewest frames one callback has asked for. Empty callbacks do not count.
    ///
    /// Before the first callback this is the expected size: the stream's buffer size, or, where the
    /// backend cannot say and none was asked for, the graph's largest block.
    pub min_callback: Samples,
    /// The most frames one callback has asked for. Before the first callback it is the expected
    /// size, as for [`min_callback`](Self::min_callback).
    pub max_callback: Samples,
    /// The total time spent inside the callback.
    pub busy: Duration,
    /// The highest share of its time budget that a callback has used.
    ///
    /// The budget is how long the callback's frames take to play: 1.0 is all of it, and above 1.0
    /// the sound arrives late.
    pub peak_load: f32,
    /// The number of callbacks that took longer than their frames take to play.
    pub over_budget: u64,
    /// The number of values that were too large for the device's integer format and were clipped.
    pub clipped: u64,
    /// The number of blocks in which a connected graph output or channel did not exist, and so
    /// played silence.
    pub unrouted: u64,
    /// The number of underruns and overruns the backend has reported: glitches where sound was not
    /// delivered in time.
    pub xruns: u64,
    /// The number of errors from the backend that were dropped because there was no room to queue
    /// them as an [`Event`](crate::Event).
    pub events_lost: u64,
    /// How long after the newest callback its first frame reaches the speaker's converter (the
    /// chip that turns numbers into a signal), as the backend reported it, with the delay of the
    /// resampling added if there is one.
    ///
    /// `None` before the first callback, and when the backend gives a playback time earlier than
    /// the callback's.
    pub latency: Option<Duration>,
    /// From the newest callback with a playback time.
    heard: Option<Anchor>,
}

impl Status {
    /// Returns the first frame at which a change sent now can still take effect.
    ///
    /// Use it to schedule a change to a transport (the graph's play position and tempo).
    /// `graph_latency` is the delay of the graph's own nodes, from
    /// [`Graph::output_latency`](tutti_graph::Graph::output_latency). The result is
    /// [`next_frame`](Self::next_frame) plus `graph_latency` plus one largest callback.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use tutti_audio_device::Output;
    /// use tutti_audio_device::tutti_graph::{Frame, Graph};
    ///
    /// fn first_free_frame(output: &Output<f32>, graph: &Graph<f32>) -> Frame {
    ///     output.status().earliest_frame(graph.output_latency().get())
    /// }
    /// ```
    ///
    /// # How much margin it leaves
    ///
    /// The extra callback covers one more callback starting between this reading and the change
    /// reaching the graph. It does not cover your thread being stopped for longer than one callback
    /// lasts (1.3 ms for 64 frames at 48 kHz), or a backend that asks for several buffers at once,
    /// as some do when they start. Add frames of your own where you need more; a node counts a
    /// change that arrives late.
    ///
    /// The device's latency is not included: it delays when a frame is heard, not when it is
    /// rendered.
    #[must_use]
    pub fn earliest_frame(&self, graph_latency: Samples) -> Frame {
        Frame::new(
            self.next_frame
                .get()
                .saturating_add(graph_latency.get() as u64)
                .saturating_add(self.max_callback.get() as u64),
        )
    }

    /// Returns when `frame` is heard at the speaker.
    ///
    /// The time is worked out from the newest callback that came with a playback time, at the
    /// graph's sample rate. Returns `None` before there is such a callback, and for a time
    /// [`Instant`] cannot hold.
    ///
    /// A stream that has stalled does not move this on, so for a frame far past
    /// [`next_frame`](Self::next_frame) the answer is a guess.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use tutti_audio_device::Output;
    /// use tutti_audio_device::web_time::Instant;
    ///
    /// /// When the next frame to be rendered will be heard.
    /// fn next_heard(output: &Output<f32>) -> Option<Instant> {
    ///     let status = output.status();
    ///     status.instant_of(status.next_frame)
    /// }
    /// ```
    #[must_use]
    pub fn instant_of(&self, frame: Frame) -> Option<Instant> {
        self.heard?.instant_of(frame)
    }

    /// Returns the frame heard at time `at`, to the nearest frame.
    ///
    /// It is the reverse of [`instant_of`](Self::instant_of), and also returns `None` for a time
    /// before frame 0 is heard.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use tutti_audio_device::Output;
    /// use tutti_audio_device::tutti_graph::Frame;
    /// use tutti_audio_device::web_time::Instant;
    ///
    /// fn heard_now(output: &Output<f32>) -> Option<Frame> {
    ///     output.status().frame_at(Instant::now())
    /// }
    /// ```
    #[must_use]
    pub fn frame_at(&self, at: Instant) -> Option<Frame> {
        self.heard?.frame_at(at)
    }
}

/// Counts and timings of an input stream, from [`Input::status`](crate::Input::status).
///
/// Counts run since [`open`](crate::Input::open) and are never reset. Frames here are the
/// device's, numbered from 0 at the first callback, and dropped frames are numbered with the rest.
///
/// # Examples
///
/// ```no_run
/// use tutti_audio_device::Input;
///
/// fn report(input: &Input<f32>) {
///     let status = input.status();
///     println!("{} frames recorded, {} dropped", status.frames, status.dropped);
/// }
/// ```
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct InputStatus {
    /// The number of callbacks started.
    pub callbacks: u64,
    /// The number of frames those callbacks brought.
    pub frames: u64,
    /// The number of frames dropped because the inlet's buffer had no room. The newest are the ones
    /// dropped.
    pub dropped: u64,
    /// The total time spent inside the callback.
    pub busy: Duration,
    /// The number of underruns and overruns the backend has reported: glitches where sound was not
    /// taken in time.
    pub xruns: u64,
    /// The number of errors from the backend that were dropped because there was no room to queue
    /// them as an [`Event`](crate::Event).
    pub events_lost: u64,
    /// How long before the newest callback its first frame was at the microphone's converter, as
    /// the backend reported it.
    ///
    /// `None` before the first callback, and when the backend gives a capture time later than the
    /// callback's.
    pub latency: Option<Duration>,
    /// From the newest callback with a capture time.
    captured: Option<Anchor>,
    /// The device frames of the callbacks that have ended.
    done: u64,
    /// The end of the newest callback that dropped frames.
    drop_end: u64,
    /// The frames the writer had accepted when this stream took it.
    pub(crate) before: u64,
}

impl InputStatus {
    /// Returns when `frame` was recorded.
    ///
    /// The time is worked out from the newest callback that came with a capture time, at the
    /// stream's sample rate. Returns `None` before there is such a callback, and for a time
    /// [`Instant`] cannot hold.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use tutti_audio_device::Input;
    /// use tutti_audio_device::tutti_graph::Frame;
    /// use tutti_audio_device::web_time::Instant;
    ///
    /// fn first_recorded(input: &Input<f32>) -> Option<Instant> {
    ///     input.status().captured_at(Frame::new(0))
    /// }
    /// ```
    #[must_use]
    pub fn captured_at(&self, frame: Frame) -> Option<Instant> {
        self.captured?.instant_of(frame)
    }

    /// Returns the frame recorded at time `at`, to the nearest frame.
    ///
    /// It is the reverse of [`captured_at`](Self::captured_at), and also returns `None` for a time
    /// before frame 0 was recorded. [`accepted_frame`](Self::accepted_frame) has an example.
    #[must_use]
    pub fn frame_at(&self, at: Instant) -> Option<Frame> {
        self.captured?.frame_at(at)
    }

    /// Returns the number the inlet uses for device frame `frame`.
    ///
    /// An inlet counts the frames it has accepted, which is what the `input` field of an
    /// [`InletPosition`](tutti_nodes_inlet::InletPosition) means. That count includes frames its
    /// writer accepted before this stream opened and leaves out dropped ones, so it differs from
    /// the device's numbering. Use this to find where in the graph's output a recorded moment ended
    /// up.
    ///
    /// Returns `None` for a frame whose callback has not ended. It also returns `None` for a frame
    /// in or before the newest callback that dropped frames, because this reading cannot tell its
    /// number.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use tutti_audio_device::Input;
    /// use tutti_audio_device::web_time::Instant;
    ///
    /// /// The inlet's number for what was recorded at `at`.
    /// fn inlet_frame(input: &Input<f32>, at: Instant) -> Option<u64> {
    ///     let status = input.status();
    ///     status.accepted_frame(status.frame_at(at)?)
    /// }
    /// ```
    #[must_use]
    pub fn accepted_frame(&self, frame: Frame) -> Option<u64> {
        let frame = frame.get();
        (self.drop_end <= frame && frame < self.done).then(|| self.before + frame - self.dropped)
    }
}

/// A frame and the time it is at the converter.
#[derive(Clone, Copy, Debug)]
struct Anchor {
    frame: u64,
    at: Instant,
    rate: SampleRate,
}

impl Anchor {
    /// The anchor of `frame`, at `nanos` on the stream's clock, which reads `stream_now` at
    /// `now`; `None` for `NONE` and for a time `Instant` cannot hold.
    fn new(
        rate: SampleRate,
        frame: u64,
        nanos: u64,
        stream_now: Duration,
        now: Instant,
    ) -> Option<Self> {
        if nanos == NONE {
            return None;
        }
        let time = Duration::from_nanos(nanos);
        let at = match time.checked_sub(stream_now) {
            Some(ahead) => now.checked_add(ahead),
            None => now.checked_sub(stream_now - time),
        }?;
        Some(Self { frame, at, rate })
    }

    fn instant_of(self, frame: Frame) -> Option<Instant> {
        let frames = frame.get().abs_diff(self.frame);
        let apart = Duration::from_secs_f64(frames as f64 / self.rate.get());
        if frame.get() >= self.frame {
            self.at.checked_add(apart)
        } else {
            self.at.checked_sub(apart)
        }
    }

    fn frame_at(self, at: Instant) -> Option<Frame> {
        let frames = |apart: Duration| (apart.as_secs_f64() * self.rate.get()).round() as u64;
        let frame = match at.checked_duration_since(self.at) {
            Some(after) => self.frame.checked_add(frames(after))?,
            None => self.frame.checked_sub(frames(self.at.duration_since(at)))?,
        };
        Some(Frame::new(frame))
    }
}

/// No value: no latency, or no timed callback yet.
const NONE: u64 = u64::MAX;

/// What the callback publishes: words only, so that it crosses the seqlock as it is.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Counts {
    callbacks: u64,
    frames: u64,
    next_frame: u64,
    rendered: u64,
    min_callback: u64,
    max_callback: u64,
    busy_nanos: u64,
    peak_load: f64,
    over_budget: u64,
    clipped: u64,
    unrouted: u64,
    latency_nanos: u64,
    /// The first frame of the newest timed callback, and when it is heard on the stream's
    /// clock; `playback_nanos` is `NONE` before one.
    timed_frame: u64,
    playback_nanos: u64,
}

impl Counts {
    /// The counts of a stream that has not called back: the renderer is at `frame` and the
    /// stream's buffer is `buffer` frames.
    fn before_first(frame: u64, buffer: usize) -> Self {
        Self {
            next_frame: frame,
            rendered: frame,
            min_callback: buffer as u64,
            max_callback: buffer as u64,
            latency_nanos: NONE,
            playback_nanos: NONE,
            ..Self::zeroed()
        }
    }
}

/// The callback's side: the counts it adds to and the cell it publishes them in.
pub(crate) struct Tally {
    counts: Counts,
    cell: SeqLockWriter<Counts>,
}

/// The control side's end of a cell.
pub(crate) struct Readings<C: Pod = Counts> {
    cell: SeqLockReader<C>,
    /// The newest reading taken, for one the writer overlaps.
    last: Cell<C>,
    rate: SampleRate,
}

impl<C: Pod> Readings<C> {
    /// A cell that holds `counts`, and the readings of it.
    fn of(counts: C, rate: SampleRate) -> (SeqLockWriter<C>, Self) {
        let mut cell = SeqLockWriter::new();
        cell.write(counts);
        let readings = Self {
            cell: cell.reader(),
            last: Cell::new(counts),
            rate,
        };
        (cell, readings)
    }

    /// The newest counts. Never waits.
    fn latest(&self) -> C {
        if let Some(counts) = self.cell.read() {
            self.last.set(counts);
        }
        self.last.get()
    }
}

/// A tally and its readings, for a renderer at `frame` in a stream of `buffer` frames.
pub(crate) fn tally(rate: SampleRate, frame: u64, buffer: usize) -> (Tally, Readings) {
    let counts = Counts::before_first(frame, buffer);
    let (cell, readings) = Readings::of(counts, rate);
    (Tally { counts, cell }, readings)
}

impl Tally {
    /// A callback for `frames` frames of the graph starts, of which one as long can have up to
    /// `max_frames`, the renderer being at `frame`, `latency` before
    /// it is heard at `playback` on the stream's clock; `None` when the backend states a
    /// playback time before the callback's. Publishes before anything renders.
    pub(crate) fn start(
        &mut self,
        frame: u64,
        frames: usize,
        max_frames: usize,
        timing: Option<(Duration, Duration)>,
    ) {
        let counts = &mut self.counts;
        let size = frames as u64;
        if size > 0 {
            if counts.frames == 0 {
                counts.min_callback = size;
                counts.max_callback = max_frames as u64;
            } else {
                counts.min_callback = counts.min_callback.min(size);
                counts.max_callback = counts.max_callback.max(max_frames as u64);
            }
        }
        counts.callbacks += 1;
        counts.frames += size;
        counts.next_frame = frame + size;
        counts.latency_nanos = NONE;
        if let Some((latency, playback)) = timing {
            counts.latency_nanos = nanos(latency);
            counts.timed_frame = frame;
            counts.playback_nanos = nanos(playback);
        }
        self.cell.write(*counts);
    }

    /// The callback ends, having taken `took` for frames that play for `budget` seconds.
    pub(crate) fn finish(&mut self, budget: f64, took: Duration, clipped: u64, unrouted: u64) {
        let counts = &mut self.counts;
        counts.busy_nanos = counts.busy_nanos.saturating_add(nanos(took));
        counts.clipped = counts.clipped.saturating_add(clipped);
        counts.unrouted = counts.unrouted.saturating_add(unrouted);
        counts.rendered = counts.next_frame;
        if budget > 0.0 {
            let load = took.as_secs_f64() / budget;
            counts.peak_load = counts.peak_load.max(load);
            counts.over_budget += u64::from(load > 1.0);
        }
        self.cell.write(*counts);
    }
}

fn nanos(duration: Duration) -> u64 {
    // Short of `NONE`, five centuries in.
    u64::try_from(duration.as_nanos())
        .unwrap_or(NONE - 1)
        .min(NONE - 1)
}

impl Readings {
    /// The newest reading, with the stream's clock reading `stream_now` at `now`.
    pub(crate) fn read(&self, stream_now: Duration, now: Instant) -> Status {
        let counts = self.latest();
        let heard = Anchor::new(
            self.rate,
            counts.timed_frame,
            counts.playback_nanos,
            stream_now,
            now,
        );
        Status {
            callbacks: counts.callbacks,
            frames: counts.frames,
            next_frame: Frame::new(counts.next_frame),
            rendered: Frame::new(counts.rendered),
            min_callback: Samples::new(counts.min_callback as usize),
            max_callback: Samples::new(counts.max_callback as usize),
            busy: Duration::from_nanos(counts.busy_nanos),
            peak_load: counts.peak_load as f32,
            over_budget: counts.over_budget,
            clipped: counts.clipped,
            unrouted: counts.unrouted,
            xruns: 0,
            events_lost: 0,
            latency: (counts.latency_nanos != NONE)
                .then(|| Duration::from_nanos(counts.latency_nanos)),
            heard,
        }
    }
}

/// As [`Counts`], for capture.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct InputCounts {
    callbacks: u64,
    frames: u64,
    dropped: u64,
    busy_nanos: u64,
    latency_nanos: u64,
    timed_frame: u64,
    capture_nanos: u64,
    done: u64,
    drop_end: u64,
}

/// The input callback's side.
pub(crate) struct InputTally {
    counts: InputCounts,
    cell: SeqLockWriter<InputCounts>,
}

pub(crate) fn input_tally(rate: SampleRate) -> (InputTally, Readings<InputCounts>) {
    let counts = InputCounts {
        latency_nanos: NONE,
        capture_nanos: NONE,
        ..InputCounts::zeroed()
    };
    let (cell, readings) = Readings::of(counts, rate);
    (InputTally { counts, cell }, readings)
}

impl InputTally {
    /// A callback with `frames` frames starts, the first of them captured at `capture` on the
    /// stream's clock, `latency` before the callback; `None` when the backend states a capture
    /// time after the callback's.
    pub(crate) fn start(&mut self, frames: usize, timing: Option<(Duration, Duration)>) {
        let counts = &mut self.counts;
        counts.latency_nanos = NONE;
        if let Some((latency, capture)) = timing {
            counts.latency_nanos = nanos(latency);
            counts.timed_frame = counts.frames;
            counts.capture_nanos = nanos(capture);
        }
        counts.callbacks += 1;
        counts.frames += frames as u64;
        self.cell.write(*counts);
    }

    /// The callback ends, having taken `took` and dropped `dropped` frames.
    pub(crate) fn finish(&mut self, took: Duration, dropped: u64) {
        let counts = &mut self.counts;
        counts.busy_nanos = counts.busy_nanos.saturating_add(nanos(took));
        counts.dropped = counts.dropped.saturating_add(dropped);
        counts.done = counts.frames;
        if dropped > 0 {
            counts.drop_end = counts.frames;
        }
        self.cell.write(*counts);
    }
}

impl Readings<InputCounts> {
    pub(crate) fn read(&self, stream_now: Duration, now: Instant) -> InputStatus {
        let counts = self.latest();
        let captured = Anchor::new(
            self.rate,
            counts.timed_frame,
            counts.capture_nanos,
            stream_now,
            now,
        );
        InputStatus {
            callbacks: counts.callbacks,
            frames: counts.frames,
            dropped: counts.dropped,
            busy: Duration::from_nanos(counts.busy_nanos),
            xruns: 0,
            events_lost: 0,
            latency: (counts.latency_nanos != NONE)
                .then(|| Duration::from_nanos(counts.latency_nanos)),
            captured,
            done: counts.done,
            drop_end: counts.drop_end,
            before: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    //! The arithmetic of times and load, over constructed times.

    use super::*;

    const RATE: SampleRate = SampleRate::HZ_48000;

    fn read(readings: &Readings, stream_now: u64, now: Instant) -> Status {
        readings.read(Duration::from_millis(stream_now), now)
    }

    #[test]
    fn a_frame_is_heard_at_its_distance_from_the_timed_one() {
        let (mut tally, readings) = tally(RATE, 1000, 480);
        let now = Instant::now();
        let status = read(&readings, 0, now);
        assert_eq!(status.instant_of(Frame::new(1000)), None);
        assert_eq!(status.frame_at(now), None);
        assert_eq!(status.latency, None);

        // Frame 1000 is heard at 530 ms on the stream's clock, 30 ms after the callback.
        let timing = (Duration::from_millis(30), Duration::from_millis(530));
        tally.start(1000, 480, 480, Some(timing));
        // Read when the stream's clock is at 510 ms: 20 ms before the frame is heard.
        let status = read(&readings, 510, now);
        let ms = Duration::from_millis;
        assert_eq!(status.latency, Some(ms(30)));
        assert_eq!(status.instant_of(Frame::new(1000)), Some(now + ms(20)));
        assert_eq!(status.instant_of(Frame::new(1480)), Some(now + ms(30)));
        assert_eq!(status.instant_of(Frame::new(520)), Some(now + ms(10)));
        assert_eq!(status.frame_at(now + ms(20)), Some(Frame::new(1000)));
        assert_eq!(status.frame_at(now + ms(30)), Some(Frame::new(1480)));
        assert_eq!(status.frame_at(now), Some(Frame::new(40)));
        // Before frame 0.
        assert_eq!(status.frame_at(now - ms(5)), None);
        // Read after the frame was heard.
        let status = read(&readings, 540, now);
        assert_eq!(status.instant_of(Frame::new(1000)), Some(now - ms(10)));
    }

    #[test]
    fn frames_count_as_rendered_when_their_callback_ends() {
        let (mut tally, readings) = tally(RATE, 1000, 480);
        let now = Instant::now();
        assert_eq!(read(&readings, 0, now).rendered, Frame::new(1000));
        tally.start(1000, 480, 480, None);
        let status = read(&readings, 0, now);
        assert_eq!(status.rendered, Frame::new(1000));
        assert_eq!(status.next_frame, Frame::new(1480));
        tally.finish(0.01, Duration::ZERO, 0, 0);
        assert_eq!(read(&readings, 0, now).rendered, Frame::new(1480));
    }

    #[test]
    fn a_callback_with_no_usable_time_states_no_latency_and_keeps_the_last_time() {
        let (mut tally, readings) = tally(RATE, 0, 480);
        let now = Instant::now();
        let ms = Duration::from_millis;
        tally.start(0, 480, 480, Some((ms(10), ms(100))));
        tally.start(480, 480, 480, None);
        let status = read(&readings, 100, now);
        assert_eq!(status.latency, None);
        assert_eq!(status.instant_of(Frame::new(480)), Some(now + ms(10)));
    }

    #[test]
    fn load_is_the_time_taken_over_the_time_the_frames_last() {
        let (mut tally, readings) = tally(RATE, 0, 480);
        let now = Instant::now();
        let ms = Duration::from_millis;
        // 480 frames last 10 ms.
        tally.finish(0.01, ms(4), 0, 0);
        tally.finish(0.01, ms(15), 2, 1);
        tally.finish(0.01, ms(10), 1, 0);
        let status = read(&readings, 0, now);
        assert_eq!(status.busy, ms(29));
        assert_eq!(status.peak_load, 1.5);
        assert_eq!(status.over_budget, 1);
        assert_eq!(status.clipped, 3);
        assert_eq!(status.unrouted, 1);
    }
}
