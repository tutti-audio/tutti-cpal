//! Records one bar (four beats, two seconds) from the default microphone into `take.wav` in
//! the current directory, after one bar of clicks to count you in. It does not overwrite a
//! file: move an earlier `take.wav` away first.
//!
//! `cargo run --example record`
//!
//! To also hear the input, turned down by 20 dB, while it records, add `-- --monitor`. Wear
//! headphones for that: from a speaker into the microphone it feeds back.

mod take;

use std::error::Error;
use std::fs::File;
use std::io::BufWriter;
use std::thread;
use std::time::Duration;
use take::{Recorder, Side};
use tutti_cpal::cpal;
use tutti_cpal::cpal::traits::{DeviceTrait, HostTrait};
use tutti_cpal::web_time::Instant;

fn main() -> Result<(), Box<dyn Error>> {
    let monitor = std::env::args().any(|argument| argument == "--monitor");
    let host = cpal::default_host();
    let microphone = host.default_input_device().ok_or("no input device")?;
    let speakers = host.default_output_device().ok_or("no output device")?;
    let playback = speakers.default_output_config()?;
    let recording = microphone.default_input_config()?;
    // One nominal rate for both; the following inlet takes up the difference of their clocks.
    let input = Side {
        device: &microphone,
        config: cpal::StreamConfig {
            sample_rate: playback.sample_rate(),
            ..recording.config()
        },
        format: recording.sample_format(),
    };
    let output = Side {
        device: &speakers,
        config: playback.config(),
        format: playback.sample_format(),
    };

    let file = BufWriter::new(File::create_new("take.wav")?);
    let mut recorder = Recorder::start(input, output, monitor, file)?;
    while !recorder.tick(Instant::now())? {
        thread::sleep(Duration::from_millis(10));
    }
    let (_file, report) = recorder.finish()?;
    println!(
        "{} frames, found {} after the punches, {} of them holes; lost {} at the tap, {} at the \
         device and {} at the inlet; {} xruns",
        report.frames,
        report.delay,
        report.holes,
        report.tap_lost,
        report.input_dropped,
        report.inlet_lost,
        report.xruns,
    );
    Ok(())
}
