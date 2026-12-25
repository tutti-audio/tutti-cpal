//! The `record` example's recorder, on two fake devices.

#[path = "../../examples/record/take.rs"]
mod take;

use std::io::Cursor;
use std::time::Duration;
use take::{Recorder, Report, Side};
use tutti_cpal::cpal::{BufferSize, Error, ErrorKind, SampleFormat, StreamConfig};
use tutti_cpal::web_time::Instant;
use tutti_cpal_testing::Fake;

/// The frames of each callback of both devices.
const PERIOD: usize = 480;
/// The frames of a bar of four beats at 120 a minute.
const BAR: usize = 96_000;
/// How long after its capture a frame arrives, and how long before it is heard.
const IN_LATENCY: Duration = Duration::from_millis(30);
const OUT_LATENCY: Duration = Duration::from_millis(20);

/// The two devices, their callbacks a period apart, and what went through them.
struct Room {
    input: Fake,
    output: Fake,
    periods: usize,
    /// Everything played.
    heard: Vec<f32>,
}

impl Room {
    fn new() -> Self {
        let room = Self {
            input: Fake::new(),
            output: Fake::new(),
            periods: 0,
            heard: Vec::new(),
        };
        room.input.set_buffer_size(PERIOD as u32);
        room.output.set_buffer_size(PERIOD as u32);
        room
    }

    fn record(&self, monitor: bool) -> Recorder<Cursor<Vec<u8>>> {
        let config = StreamConfig {
            channels: 1,
            sample_rate: 48_000,
            buffer_size: BufferSize::Default,
        };
        let (input, output) = (self.input.device(), self.output.device());
        let side = |device| Side {
            device,
            config,
            format: SampleFormat::F32,
        };
        let file = Cursor::new(Vec::new());
        Recorder::start(side(&input), side(&output), monitor, file).unwrap()
    }

    /// A callback of each device, `microphone` saying what input frame `n` is.
    fn period(&mut self, microphone: impl Fn(usize) -> f32) {
        let start = self.periods * PERIOD;
        let now = Duration::from_millis(10 * (self.periods as u64 + 1)) + IN_LATENCY;
        let arriving: Vec<f32> = (start..start + PERIOD).map(microphone).collect();
        self.input.input(&arriving, now, now - IN_LATENCY);
        let mut playing = [0.0_f32; PERIOD];
        self.output.output(&mut playing, now, now + OUT_LATENCY);
        self.heard.extend_from_slice(&playing);
        self.periods += 1;
    }

    fn run(
        &mut self,
        recorder: &mut Recorder<Cursor<Vec<u8>>>,
        microphone: impl Fn(usize) -> f32 + Copy,
    ) {
        for _ in 0..3 * BAR / PERIOD {
            self.period(microphone);
            if recorder.tick(Instant::now()).unwrap() {
                return;
            }
        }
        panic!("the take did not end");
    }
}

/// The samples of a mono `f32` WAV file.
fn samples(file: &[u8]) -> Vec<f32> {
    let data = file.windows(4).position(|w| w == b"data").unwrap() + 8;
    let (samples, _) = file[data..].as_chunks::<4>();
    samples.iter().map(|&s| f32::from_le_bytes(s)).collect()
}

fn finish(recorder: Recorder<Cursor<Vec<u8>>>) -> (Vec<f32>, Report) {
    let (file, report) = recorder.finish().unwrap();
    (samples(file.get_ref()), report)
}

#[test]
fn a_take_is_one_bar_and_what_was_played_in_time_is_in_its_place() {
    let mut room = Room::new();
    let mut recorder = room.record(false);
    // The play starts a period into the output, so a player who answers output frame `played`
    // is on beat 4 plus 10,000 frames. The frame is heard 30 ms after the count of output
    // frames, and input frame `n` was captured 20 ms before the count of input frames, so the
    // answer is input frame `played + 2,400`.
    let played = PERIOD + BAR + 10_000;
    let step = played + 2_400;
    room.run(&mut recorder, move |n| if n < step { 0.0 } else { 0.5 });
    let (take, report) = finish(recorder);

    assert_eq!((report.frames, take.len()), (BAR as u64, BAR));
    let losses = [
        report.holes,
        report.tap_lost,
        report.input_dropped,
        report.inlet_lost,
        report.xruns,
    ];
    assert_eq!(losses, [0; 5], "{report:?}");
    // 30 ms in, 20 ms out, the inlet's resampler and the callback or so its ring holds two
    // seconds in, less half a callback.
    let ring = report.delay - (1_440 + 960 + 31 - 240);
    assert!((480..600).contains(&ring), "{report:?}");
    let expected = played - (PERIOD + BAR);
    let found = take.iter().position(|&s| s > 0.25).unwrap();
    assert!(
        found.abs_diff(expected) <= PERIOD * 5 / 8,
        "{found} {expected} {report:?}"
    );
}

#[test]
fn the_input_is_heard_only_when_monitoring() {
    for (monitor, level) in [(false, 0.0), (true, 0.05)] {
        let mut room = Room::new();
        let _recorder = room.record(monitor);
        for _ in 0..40 {
            room.period(|_| 0.5);
        }
        // Between the first click and the second, once the inlet gives what it was given.
        let between = room.heard[12_000];
        assert!((between - level).abs() < 0.001, "{monitor}: {between}");
    }
}

#[test]
fn a_recording_ends_when_a_stream_stalls_or_goes() {
    let mut room = Room::new();
    let mut recorder = room.record(false);
    room.period(|_| 0.0);
    let start = Instant::now();
    assert!(!recorder.tick(start).unwrap());
    let stalled = recorder.tick(start + Duration::from_secs(2));
    assert!(stalled.unwrap_err().to_string().contains("stopped calling"));
    room.input.error(Error::new(ErrorKind::DeviceNotAvailable));
    let gone = recorder.tick(start);
    assert!(gone.unwrap_err().to_string().contains("gone"));
}
