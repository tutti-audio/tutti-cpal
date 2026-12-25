//! A sine at -40 dBFS that carries on when its device goes away, on whichever device is the
//! default then. Unplug headphones to see it. Ctrl-C ends it.
//!
//! `cargo run --example unplug`

use std::thread;
use std::time::Duration;
use tutti_cpal::cpal::traits::{DeviceTrait, HostTrait};
use tutti_cpal::tutti_graph::{ChannelMap, Graph, NodeKey, Port, Renderer, SampleRate, Wire};
use tutti_cpal::web_time::Instant;
use tutti_cpal::{Event, Output, Routing, StallTimer, cpal};
use tutti_nodes_oscillator::{Oscillator, OscillatorWave};
use tutti_units::{Amplitude, Hz};

const SPEAKER: NodeKey = NodeKey::new(2);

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
        while let Ok(event) = output.try_recv() {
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
    let parts = Graph::<f32>::builder().sample_rate(rate).build()?;
    let mut graph = parts.graph;

    let amplitude = Amplitude::new(0.01).ok_or("no amplitude")?;
    let (sine, _controls) = Oscillator::new(OscillatorWave::Sine, Hz::new(440.0), amplitude);
    let oscillator = NodeKey::new(1);
    let added = graph.add(oscillator, sine).map_err(|e| e.to_string())?;
    let [out] = added.audio_outputs().indices()?;
    let sink = graph.add_output(SPEAKER, ChannelMap::MONO)?;
    graph.connect(Wire::audio(Port::new(oscillator, out), sink))?;
    graph.commit()?;

    let mut renderer: Renderer<f32> = parts.renderer;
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
