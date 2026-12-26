//! Plays a quiet 440 Hz tone (-40 dB below full volume) on the default output for five
//! seconds, then prints what the stream counted.
//!
//! `cargo run --example sine`

mod patch;

use patch::{Patch, SPEAKER, patch};
use std::thread;
use std::time::Duration;
use tutti_cpal::cpal::traits::{DeviceTrait, HostTrait};
use tutti_cpal::tutti_graph::SampleRate;
use tutti_cpal::{Output, Routing, cpal};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no output device")?;
    let supported = device.default_output_config()?;
    let config = supported.config();

    // The graph runs at the device's rate: `open` does not resample.
    let rate = SampleRate::new(f64::from(config.sample_rate)).ok_or("no sample rate")?;
    // `graph` is bound before the stream, so it goes after it: the stream holds its renderer.
    let Patch {
        renderer,
        graph: _graph,
    } = patch(rate)?;

    // The one graph channel goes to the first two device channels.
    let mut routing = Routing::new();
    for channel in 0..config.channels.min(2) {
        routing = routing.connect(SPEAKER, 0, channel);
    }
    let output = Output::open(
        &device,
        config,
        supported.sample_format(),
        routing,
        renderer,
    )?;
    output.play()?;
    thread::sleep(Duration::from_secs(5));
    let status = output.status();
    println!(
        "{} callbacks, {} frames, {} xruns, latency {:?}",
        status.callbacks, status.frames, status.xruns, status.latency
    );
    Ok(())
}
