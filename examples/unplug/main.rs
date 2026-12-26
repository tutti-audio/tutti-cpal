//! Plays a quiet 440 Hz tone on the default output, and when that device goes away, carries
//! on with whichever device is the default then. Unplug headphones to see it. Ctrl-C ends it.
//!
//! `cargo run --example unplug`

#[path = "../sine/patch.rs"]
mod patch;

use patch::{Patch, SPEAKER, patch};
use std::thread;
use std::time::Duration;
use tutti_cpal::cpal::traits::{DeviceTrait, HostTrait};
use tutti_cpal::tutti_graph::SampleRate;
use tutti_cpal::web_time::Instant;
use tutti_cpal::{Event, Output, Routing, StallTimer, cpal};

/// The default output device, its configuration and its sample format.
fn default_output() -> Option<(cpal::Device, cpal::StreamConfig, cpal::SampleFormat)> {
    let device = cpal::default_host().default_output_device()?;
    let supported = device.default_output_config().ok()?;
    Some((device, supported.config(), supported.sample_format()))
}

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
    let (_, config, _) = default_output().ok_or("no output device")?;
    // The graph keeps the first device's rate, and every later stream is opened at it.
    let graph_rate = config.sample_rate;
    let rate = SampleRate::new(f64::from(graph_rate)).ok_or("no sample rate")?;
    // `graph` is bound before the streams, so it goes after them: they hold its renderer.
    let Patch {
        mut renderer,
        graph: _graph,
    } = patch(rate)?;

    loop {
        let Some((device, mut config, format)) = default_output() else {
            thread::sleep(Duration::from_secs(1));
            continue;
        };
        config.sample_rate = graph_rate;
        let mut routing = Routing::new();
        for channel in 0..config.channels.min(2) {
            routing = routing.connect(SPEAKER, 0, channel);
        }
        let output = match Output::open(&device, config, format, routing, renderer) {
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
