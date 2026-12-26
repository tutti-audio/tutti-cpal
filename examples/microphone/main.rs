//! Plays the default microphone on the default output for ten seconds, turned down by 20 dB
//! (a tenth of the level), then prints how much sound was lost on the way.
//!
//! Wear headphones: from a speaker into the microphone it feeds back.
//!
//! `cargo run --example microphone`

mod patch;

use patch::{Patch, SPEAKER, patch};
use std::thread;
use std::time::Duration;
use tutti_cpal::cpal::traits::{DeviceTrait, HostTrait};
use tutti_cpal::tutti_graph::SampleRate;
use tutti_cpal::{Input, Output, Routing, cpal};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let host = cpal::default_host();
    let microphone = host.default_input_device().ok_or("no input device")?;
    let speakers = host.default_output_device().ok_or("no output device")?;
    let playback = speakers.default_output_config()?;
    let recording = microphone.default_input_config()?;
    // Both streams run at one nominal rate. Their clocks still differ, which is what the
    // following inlet is for.
    let config = cpal::StreamConfig {
        sample_rate: playback.sample_rate(),
        ..recording.config()
    };

    let rate = SampleRate::new(f64::from(config.sample_rate)).ok_or("no sample rate")?;
    // `graph` is bound before the streams, so it goes after them: they hold its renderer.
    let Patch {
        renderer,
        graph: _graph,
        writer,
        inlet,
    } = patch(rate)?;

    let mut routing = Routing::new();
    for channel in 0..playback.channels().min(2) {
        routing = routing.connect(SPEAKER, 0, channel);
    }
    let output = Output::open(
        &speakers,
        playback.config(),
        playback.sample_format(),
        routing,
        renderer,
    )?;
    // The microphone's first channel.
    let input = Input::open(&microphone, config, recording.sample_format(), &[0], writer)?;
    output.play()?;
    input.play()?;
    thread::sleep(Duration::from_secs(10));
    let status = input.status();
    println!(
        "{} frames captured, {} dropped, {} lost at the inlet",
        status.frames,
        status.dropped,
        inlet.losses().lost
    );
    Ok(())
}
