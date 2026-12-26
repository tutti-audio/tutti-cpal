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
use tutti_cpal::Device;
use tutti_cpal::tutti_audio_device::{Input, InputDevice, Output, OutputDevice, Routing};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let microphone = Device::default_input().ok_or("no input device")?;
    let speakers = Device::default_output().ok_or("no output device")?;
    let playback = speakers.output_config(None)?;
    // Both streams run at one nominal rate. Their clocks still differ, which is what the
    // following inlet is for.
    let rate = playback.sample_rate;
    let recording = microphone.input_config(Some(rate))?;
    // `graph` is bound before the streams, so it goes after them: they hold its renderer.
    let Patch {
        renderer,
        graph: _graph,
        writer,
        inlet,
    } = patch(rate)?;

    let mut routing = Routing::new();
    for channel in 0..u16::from(playback.channels).min(2) {
        routing = routing.connect(SPEAKER, 0, channel);
    }
    let output = Output::open(&speakers, playback, routing, renderer)?;
    // The microphone's first channel.
    let input = Input::open(&microphone, recording, &[0], writer)?;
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
