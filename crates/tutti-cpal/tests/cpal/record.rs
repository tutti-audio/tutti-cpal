//! The `record` example's recorder, on two fake devices that keep one time.

#[path = "../../examples/record/take.rs"]
mod take;

use crate::fake::Fake;
use std::io::Cursor;
use std::time::Duration;
use take::{Recorder, Side};
use tutti_cpal::cpal::{Error, ErrorKind};
use tutti_cpal::tutti_audio_device::StreamConfig;
use tutti_cpal::tutti_audio_device::tutti_buffers::{ChannelCount, SampleFormat};
use tutti_cpal::tutti_audio_device::tutti_graph::SampleRate;
use tutti_cpal::tutti_audio_device::web_time::Instant;

const RATE: usize = 48_000;
/// The frames of a bar of four beats at 120 a minute.
const BAR: usize = 96_000;
/// What both devices' clocks read when input frame 0 is captured.
const EPOCH: Duration = Duration::from_secs(1);

/// The figures of a pair of devices.
#[derive(Clone, Copy)]
struct Devices {
    /// The frames of each callback.
    input_frames: usize,
    output_frames: usize,
    /// How long after its first frame was captured an input callback comes, and how long after
    /// an output callback its first frame is heard.
    input_latency: Duration,
    output_latency: Duration,
    /// How long after the input the output starts to call back.
    output_late: Duration,
    /// Whether the input states when it captured.
    input_is_timed: bool,
    /// How much faster the input's clock runs than the output's, in parts per million.
    drift: f64,
}

impl Devices {
    fn new(input_frames: usize, output_frames: usize, input_ms: u64, output_ms: u64) -> Self {
        Self {
            input_frames,
            output_frames,
            input_latency: Duration::from_millis(input_ms),
            output_latency: Duration::from_millis(output_ms),
            output_late: Duration::ZERO,
            input_is_timed: true,
            drift: 0.0,
        }
    }
}

fn frames(time: Duration) -> usize {
    (time.as_secs_f64() * RATE as f64).round() as usize
}

fn time(frames: usize) -> Duration {
    Duration::from_secs_f64(frames as f64 / RATE as f64)
}

/// The two devices and what went through them.
struct Room {
    devices: Devices,
    input: Fake,
    output: Fake,
    input_calls: usize,
    output_calls: usize,
    /// Everything played.
    heard: Vec<f32>,
}

impl Room {
    fn new(devices: Devices) -> Self {
        let room = Self {
            devices,
            input: Fake::new(),
            output: Fake::new(),
            input_calls: 0,
            output_calls: 0,
            heard: Vec::new(),
        };
        let start = Instant::now();
        for (fake, frames) in [
            (&room.input, devices.input_frames),
            (&room.output, devices.output_frames),
        ] {
            fake.run_clock(start, EPOCH);
            fake.set_buffer_size(frames as u32);
        }
        room
    }

    fn record(&self, monitor: bool) -> Recorder<Cursor<Vec<u8>>> {
        let config = StreamConfig {
            channels: ChannelCount::MONO,
            sample_rate: SampleRate::new(RATE as f64).unwrap(),
            format: SampleFormat::F32,
            buffer_size: None,
        };
        let (input, output) = (self.input.device(), self.output.device());
        let side = |device| Side { device, config };
        let file = Cursor::new(Vec::new());
        Recorder::start(side(&input), side(&output), monitor, file).unwrap()
    }

    /// The next callback of whichever device has one first, `microphone` saying what input
    /// frame `n` is; `true` for an output callback.
    fn call(&mut self, microphone: impl Fn(usize) -> f32) -> bool {
        let devices = self.devices;
        let first = self.input_calls * devices.input_frames;
        let captured = EPOCH + time(first).div_f64(1.0 + devices.drift * 1e-6);
        let arrives = captured + devices.input_latency;
        let frame = self.output_calls * devices.output_frames;
        let plays = EPOCH + devices.input_latency + devices.output_late + time(frame);
        if arrives <= plays {
            let buffer: Vec<f32> = (first..first + devices.input_frames)
                .map(microphone)
                .collect();
            let captured = if devices.input_is_timed {
                captured
            } else {
                arrives + Duration::from_millis(1)
            };
            self.input.input(&buffer, arrives, captured);
            self.input_calls += 1;
            false
        } else {
            let mut buffer = vec![0.0_f32; devices.output_frames];
            self.output
                .output(&mut buffer, plays, plays + devices.output_latency);
            self.heard.extend_from_slice(&buffer);
            self.output_calls += 1;
            true
        }
    }

    /// Calls the devices until the take ends, the app's tick after each output callback.
    fn until_recorded(
        &mut self,
        recorder: &mut Recorder<Cursor<Vec<u8>>>,
        microphone: impl Fn(usize) -> f32 + Copy,
    ) -> Result<(), String> {
        while self.heard.len() < 3 * BAR {
            if self.call(microphone) {
                match recorder.tick(Instant::now()) {
                    Ok(true) => return Ok(()),
                    Ok(false) => {}
                    Err(error) => return Err(error.to_string()),
                }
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

/// A player hears the output frame `into` frames after the punch in and answers it at once with
/// one sample: it belongs on frame `into` of the take.
fn pulse_lands_on_its_frame(devices: Devices, into: usize) {
    let mut room = Room::new(devices);
    let mut recorder = room.record(false);
    // The play starts one output buffer in, and the punch a bar after it.
    let punch = devices.output_frames + BAR;
    let answered = punch + into;
    // Output frame `f` is heard at this many frames past `f` on the input's count.
    let apart = devices.input_latency + devices.output_late + devices.output_latency;
    let nominal = (answered + frames(apart)) as f64;
    let pulse = (nominal * (1.0 + devices.drift * 1e-6)).round() as usize;
    room.until_recorded(&mut recorder, move |n| if n == pulse { 0.9 } else { 0.0 })
        .unwrap();
    let (file, report) = recorder.finish().unwrap();
    let take = samples(file.get_ref());

    assert_eq!((report.frames, take.len()), (BAR as u64, BAR));
    let losses = [
        report.holes,
        report.tap_lost,
        report.input_dropped,
        report.inlet_lost,
        report.xruns,
    ];
    assert_eq!(losses, [0; 5], "{report:?}");
    let (found, peak) = take
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .unwrap();
    assert!(peak.abs() > 0.3, "{peak}");
    assert!(found.abs_diff(into) <= 1, "{found} {into} {report:?}");
    // Behind the punch by at least what the inlet's ring holds.
    assert!(report.delay > 2048, "{report:?}");
}

#[test]
fn a_pulse_played_in_time_lands_on_its_frame_of_the_take() {
    pulse_lands_on_its_frame(Devices::new(480, 480, 30, 20), 10_000);
    pulse_lands_on_its_frame(Devices::new(480, 480, 45, 5), 10_000);
}

// With one device's callbacks several of the other's, the inlet's ring goes far up and down
// about its level, and the delay stays where the start put it.
#[test]
fn a_take_starts_in_its_place_whatever_the_callbacks_bring() {
    pulse_lands_on_its_frame(Devices::new(256, 1024, 30, 20), 10_000);
    pulse_lands_on_its_frame(Devices::new(1024, 256, 30, 20), 10_000);
}

// The inlet has not learned the difference this soon, and a sound drifts from its place as the
// take goes on, so this looks at the start of the take, which is what is placed.
#[test]
fn a_take_starts_in_its_place_with_the_devices_clocks_apart() {
    for drift in [1000.0, -1000.0] {
        let mut devices = Devices::new(480, 480, 30, 20);
        devices.drift = drift;
        pulse_lands_on_its_frame(devices, 200);
    }
}

#[test]
fn a_pulse_lands_on_its_frame_after_the_input_dropped_frames() {
    // The input runs 0.4 s before the output takes anything: more than the inlet's ring holds.
    let mut devices = Devices::new(480, 480, 30, 20);
    devices.output_late = Duration::from_millis(400);
    pulse_lands_on_its_frame(devices, 10_000);
}

#[test]
fn a_take_that_no_reading_can_place_is_refused() {
    let mut devices = Devices::new(480, 480, 30, 20);
    devices.input_is_timed = false;
    let mut room = Room::new(devices);
    let mut recorder = room.record(false);
    let error = room.until_recorded(&mut recorder, |_| 0.0).unwrap_err();
    assert!(error.contains("could not be placed"), "{error}");
}

#[test]
fn the_input_is_heard_only_when_monitoring() {
    for (monitor, level) in [(false, 0.0), (true, 0.05)] {
        let mut room = Room::new(Devices::new(480, 480, 30, 20));
        let _recorder = room.record(monitor);
        while room.heard.len() <= 12_000 {
            room.call(|_| 0.5);
        }
        // Between the first click and the second, once the inlet has started.
        let between = room.heard[12_000];
        assert!((between - level).abs() < 0.001, "{monitor}: {between}");
    }
}

#[test]
fn a_recording_ends_when_a_stream_stalls_or_goes() {
    let mut room = Room::new(Devices::new(480, 480, 30, 20));
    let mut recorder = room.record(false);
    while !room.call(|_| 0.0) {}
    let start = Instant::now();
    assert!(!recorder.tick(start).unwrap());
    let stalled = recorder.tick(start + Duration::from_secs(2));
    assert!(stalled.unwrap_err().to_string().contains("stopped calling"));
    room.input.error(Error::new(ErrorKind::DeviceNotAvailable));
    let gone = recorder.tick(start);
    assert!(gone.unwrap_err().to_string().contains("gone"));
}
