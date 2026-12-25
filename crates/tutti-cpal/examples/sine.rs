//! A sine at -40 dBFS on the default output, for five seconds.
//!
//! `cargo run --example sine`

use std::thread;
use std::time::Duration;
use tutti_cpal::cpal::traits::{DeviceTrait, HostTrait};
use tutti_cpal::tutti_graph::{ChannelMap, Graph, NodeKey, Port, SampleRate, Wire};
use tutti_cpal::{Output, Routing, cpal};
use tutti_nodes_oscillator::{Oscillator, OscillatorWave};
use tutti_units::{Amplitude, Hz};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no output device")?;
    let supported = device.default_output_config()?;
    let config = supported.config();

    // The graph runs at the device's rate: nothing resamples.
    let rate = SampleRate::new(f64::from(config.sample_rate)).ok_or("no sample rate")?;
    let parts = Graph::<f32>::builder().sample_rate(rate).build()?;
    let mut graph = parts.graph;

    let amplitude = Amplitude::new(0.01).ok_or("no amplitude")?;
    let (sine, _controls) = Oscillator::new(OscillatorWave::Sine, Hz::new(440.0), amplitude);
    let (oscillator, speaker) = (NodeKey::new(1), NodeKey::new(2));
    let added = graph.add(oscillator, sine).map_err(|e| e.to_string())?;
    let [out] = added.audio_outputs().indices()?;
    let sink = graph.add_output(speaker, ChannelMap::MONO)?;
    graph.connect(Wire::audio(Port::new(oscillator, out), sink))?;
    graph.commit()?;

    // The one graph channel goes to the first two device channels.
    let mut routing = Routing::new();
    for channel in 0..config.channels.min(2) {
        routing = routing.connect(speaker, 0, channel);
    }
    let output = Output::open(
        &device,
        config,
        supported.sample_format(),
        routing,
        parts.renderer,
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
