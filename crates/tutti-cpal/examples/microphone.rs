//! The default microphone through the graph to the default output at -20 dB, for ten seconds.
//! Wear headphones: from a speaker into the microphone it feeds back.
//!
//! `cargo run --example microphone`

use std::thread;
use std::time::Duration;
use tutti_cpal::cpal::traits::{DeviceTrait, HostTrait};
use tutti_cpal::tutti_graph::{ChannelMap, Graph, NodeKey, Port, SampleRate, Samples, Wire};
use tutti_cpal::tutti_nodes_inlet::FollowingInlet;
use tutti_cpal::{Input, Output, Routing, cpal};
use tutti_nodes_gain::Gain;
use tutti_units::Db;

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
    let parts = Graph::<f32>::builder().sample_rate(rate).build()?;
    let mut graph = parts.graph;

    // The ring holds 2048 frames on average, which is the delay it adds: more than a callback
    // of either device brings.
    let (inlet, writer, _readings) = FollowingInlet::new(
        ChannelMap::MONO,
        Samples::new(8192),
        rate,
        Samples::new(2048),
    );
    let (gain, _controls) = Gain::new(ChannelMap::MONO, Db::new(-20.0));
    let (mic, level, speaker) = (NodeKey::new(1), NodeKey::new(2), NodeKey::new(3));
    let added = graph.add(mic, inlet).map_err(|e| e.to_string())?;
    let [mic_out] = added.audio_outputs().indices()?;
    let added = graph.add(level, gain).map_err(|e| e.to_string())?;
    let [level_in] = added.audio_inputs().indices()?;
    let [level_out] = added.audio_outputs().indices()?;
    let sink = graph.add_output(speaker, ChannelMap::MONO)?;
    graph.connect(Wire::audio(
        Port::new(mic, mic_out),
        Port::new(level, level_in),
    ))?;
    graph.connect(Wire::audio(Port::new(level, level_out), sink))?;
    graph.commit()?;

    let mut routing = Routing::new();
    for channel in 0..playback.channels().min(2) {
        routing = routing.connect(speaker, 0, channel);
    }
    let output = Output::open(
        &speakers,
        playback.config(),
        playback.sample_format(),
        routing,
        parts.renderer,
    )?;
    // The microphone's first channel.
    let input = Input::open(&microphone, config, recording.sample_format(), &[0], writer)?;
    output.play()?;
    input.play()?;
    thread::sleep(Duration::from_secs(10));
    let status = input.status();
    println!(
        "{} frames captured, {} dropped",
        status.frames, status.dropped
    );
    Ok(())
}
