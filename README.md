# tutti-cpal

[![CI](https://github.com/tutti-audio/tutti-cpal/actions/workflows/ci.yml/badge.svg)](https://github.com/tutti-audio/tutti-cpal/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://github.com/tutti-audio/tutti-cpal/blob/main/Cargo.toml)

tutti-cpal lets your Rust program make sound come out of the speakers and take it in from a
microphone, using an audio graph: sound generators and effects wired together.

* Play a [tutti-graph](https://github.com/tutti-audio/tutti-graph) graph on speakers,
  headphones or an audio interface.
* Feed a microphone or line input into the graph, to record it or add effects to it.
* Find out when a device is unplugged, and carry on with another one.
* Measure the delay and the glitches, and line up what is on screen with what is heard.

It runs on Linux, macOS, Windows and in web browsers, through
[cpal](https://github.com/RustAudio/cpal).

## Example

The crate is not on crates.io yet, so depend on it from git. The other two crates supply the
tone and its units. Keep their `rev` as written: it is the revision tutti-cpal is built with,
and with another one the types do not match.

```toml
[dependencies]
tutti-cpal = { git = "https://github.com/tutti-audio/tutti-cpal" }
tutti-nodes-oscillator = { git = "https://github.com/tutti-audio/tutti-nodes", rev = "55d4a54fe232dd957f8c066c914187ef6888b04e" }
tutti-units = { git = "https://github.com/tutti-audio/tutti-units", rev = "3c1b1b05e59207b4966eac702d26c956ed9b8d39" }
```

This plays a tone for two seconds:

```rust,no_run
use std::{thread, time::Duration};
use tutti_cpal::cpal::traits::{DeviceTrait, HostTrait};
use tutti_cpal::tutti_graph::{ChannelMap, Graph, NodeKey, Port, SampleRate, Wire};
use tutti_cpal::{Output, Routing, cpal};
use tutti_nodes_oscillator::{Oscillator, OscillatorWave};
use tutti_units::{Amplitude, Hz};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The speakers or headphones the system uses by default, and settings they accept.
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("no output device")?;
    let supported = device.default_output_config()?;
    let config = supported.config();

    // The graph has to run at the device's sample rate: `open` does not resample.
    let rate = SampleRate::new(f64::from(config.sample_rate)).ok_or("no sample rate")?;

    // A graph with one node, a 440 Hz sine wave at a tenth of full volume.
    let parts = Graph::<f32>::builder().sample_rate(rate).build()?;
    let mut graph = parts.graph;
    let amplitude = Amplitude::new(0.1).ok_or("no amplitude")?;
    let (sine, _controls) = Oscillator::new(OscillatorWave::Sine, Hz::new(440.0), amplitude);
    // Keys are names you choose for the nodes and outputs of a graph.
    let (oscillator, speaker) = (NodeKey::new(1), NodeKey::new(2));
    let added = graph.add(oscillator, sine).map_err(|e| e.to_string())?;
    let [sine_out] = added.audio_outputs().indices()?;
    // Wire the sine to a one-channel output of the graph.
    let output_port = graph.add_output(speaker, ChannelMap::MONO)?;
    graph.connect(Wire::audio(Port::new(oscillator, sine_out), output_port))?;
    graph.commit()?;

    // Play that one channel on the first two device channels: left and right.
    let mut routing = Routing::new();
    for channel in 0..config.channels.min(2) {
        routing = routing.connect(speaker, 0, channel);
    }
    // Declared after `graph`, so it is dropped before it.
    let output = Output::open(
        &device,
        config,
        supported.sample_format(),
        routing,
        parts.renderer,
    )?;
    output.play()?;
    thread::sleep(Duration::from_secs(2));
    Ok(())
}
```

## More

* The [`examples`](https://github.com/tutti-audio/tutti-cpal/tree/main/examples) directory
  records a microphone, runs a metronome and survives an unplugged device. In a clone, start
  one with `cargo run --example sine`.
* `cargo doc --open` shows the documentation of every type.
* On Linux, building needs the ALSA headers: `libasound2-dev pkg-config` on Debian and Ubuntu.
* Needs Rust 1.100 or newer.
* To work on the crate itself, see
  [CONTRIBUTING.md](https://github.com/tutti-audio/tutti-cpal/blob/main/CONTRIBUTING.md).

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/tutti-audio/tutti-cpal/blob/main/LICENSE-APACHE) or
[MIT license](https://github.com/tutti-audio/tutti-cpal/blob/main/LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
