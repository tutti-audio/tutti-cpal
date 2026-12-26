//! Plays a quiet 440 Hz tone on the default output, and when that device goes away, carries
//! on with whichever device is the default then. Unplug headphones to see it. Ctrl-C ends it.
//!
//! `cargo run --example unplug`

#[path = "../sine/patch.rs"]
mod patch;

use patch::{Patch, SPEAKER, patch};
use std::thread;
use std::time::Duration;
use tutti_cpal::Device;
use tutti_cpal::tutti_audio_device::web_time::Instant;
use tutti_cpal::tutti_audio_device::{Event, Output, OutputDevice, Routing, StallTimer};

/// Plays until the stream is lost or stops calling back.
fn until_lost(output: &Output<f32>) {
    let mut stall = StallTimer::new(Duration::from_secs(2));
    loop {
        thread::sleep(Duration::from_millis(100));
        while let Some(event) = output.next_event() {
            match event {
                Event::Notice(error) => println!("{error}"),
                gone => return println!("{gone:?}"),
            }
        }
        if stall.poll(output.status().callbacks, Instant::now()) {
            return println!("the stream stopped calling back");
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let device = Device::default_output().ok_or("no output device")?;
    // The graph keeps the first device's rate, and the sound is converted for one without it.
    let rate = device.output_config(None)?.sample_rate;
    // `graph` is bound before the streams, so it goes after them: they hold its renderer.
    let Patch {
        mut renderer,
        graph: _graph,
    } = patch(rate)?;

    loop {
        let Some((device, config)) = Device::default_output().and_then(|device| {
            let config = device.output_config(Some(rate)).ok()?;
            Some((device, config))
        }) else {
            thread::sleep(Duration::from_secs(1));
            continue;
        };
        let mut routing = Routing::new();
        for channel in 0..u16::from(config.channels).min(2) {
            routing = routing.connect(SPEAKER, 0, channel);
        }
        let output = match Output::open_resampled(&device, config, routing, renderer) {
            Ok(output) => output,
            Err(refused) => {
                println!("{refused}");
                // The renderer comes back with the refusal, for the next try.
                renderer = refused.into_inner();
                thread::sleep(Duration::from_secs(1));
                continue;
            }
        };
        match output.play() {
            Ok(()) => until_lost(&output),
            Err(error) => println!("{error}"),
        }
        renderer = output.stop()?;
        thread::sleep(Duration::from_secs(1));
    }
}
