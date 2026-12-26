//! Sound cards for tutti, through [`cpal`].
//!
//! [`Device`] is a device of the system, such as speakers or a microphone. [`tutti_audio_device`]
//! plays an *audio graph* on it, a set of sound generators and effects wired together, or records
//! from it into one.
//!
//! # Quick start
//!
//! This plays a tone for two seconds on the default device. It needs `tutti-nodes-oscillator`
//! and `tutti-units` beside this crate; the README has the `[dependencies]` lines.
//!
//! ```no_run
//! use std::{thread, time::Duration};
//! use tutti_cpal::Device;
//! use tutti_cpal::tutti_audio_device::tutti_graph::{ChannelMap, Graph, NodeKey, Port, Wire};
//! use tutti_cpal::tutti_audio_device::{Output, OutputDevice, Routing};
//! use tutti_nodes_oscillator::{Oscillator, OscillatorWave};
//! use tutti_units::{Amplitude, Hz};
//!
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     // The speakers or headphones the system uses by default, and settings they accept.
//!     let device = Device::default_output().ok_or("no output device")?;
//!     let config = device.output_config(None)?;
//!
//!     // A graph with one node, a 440 Hz sine wave at a tenth of full volume. The graph has to run at
//!     // the device's sample rate: `open` does not resample.
//!     let parts = Graph::<f32>::builder().sample_rate(config.sample_rate).build()?;
//!     let mut graph = parts.graph;
//!     let amplitude = Amplitude::new(0.1).ok_or("no amplitude")?;
//!     let (sine, _controls) = Oscillator::new(OscillatorWave::Sine, Hz::new(440.0), amplitude);
//!     // Keys are names you choose for the nodes and outputs of a graph.
//!     let (oscillator, speaker) = (NodeKey::new(1), NodeKey::new(2));
//!     let added = graph.add(oscillator, sine).map_err(|e| e.to_string())?;
//!     let [sine_out] = added.audio_outputs().indices()?;
//!     // Wire the sine to a one-channel output of the graph.
//!     let output_port = graph.add_output(speaker, ChannelMap::MONO)?;
//!     graph.connect(Wire::audio(Port::new(oscillator, sine_out), output_port))?;
//!     graph.commit()?;
//!
//!     // Play that one channel on the first two device channels: left and right.
//!     let mut routing = Routing::new();
//!     for channel in 0..u16::from(config.channels).min(2) {
//!         routing = routing.connect(speaker, 0, channel);
//!     }
//!     // Declared after `graph`, so it is dropped before it.
//!     let output = Output::open(&device, config, routing, parts.renderer)?;
//!     output.play()?;
//!     thread::sleep(Duration::from_secs(2));
//!     Ok(())
//! }
//! ```
//!
//! # What is where
//!
//! This crate has the devices, and [`tutti_audio_device`] has what is done with them: playing,
//! recording, and finding out that a device is gone. Its page says which type to use for what.
//!
//! # Examples in the repository
//!
//! Each is started with `cargo run --example <name>`:
//!
//! * `sine`: a tone on the default output.
//! * `microphone`: the default microphone, played back quieter.
//! * `record`: four beats from the microphone into a WAV file, after four clicks.
//! * `transport`: a metronome that starts, loops, changes tempo and stops.
//! * `unplug`: a tone that moves to the new default device when its device goes away.
//!
//! # Platform support
//!
//! Linux, macOS, Windows and web browsers (`wasm32-unknown-unknown`, through WebAudio).
//! Building on Linux needs the ALSA headers (`libasound2-dev` and `pkg-config` on Debian and
//! Ubuntu). It needs `std` and a target with native 64-bit atomics.
//!
//! # Crate features
//!
//! * `realtime` (default): asks the system for real-time priority for the callback's thread,
//!   where cpal starts that thread.
//! * `realtime-dbus`: asks for it on Linux through D-Bus, which needs the libdbus headers.
//! * `asio`: the ASIO audio system on Windows.
//! * `jack`: the JACK audio server.
//! * `pipewire`: the PipeWire audio server.
//! * `pulseaudio`: the PulseAudio sound server.
//! * `wasm-bindgen`: WebAudio, for web browsers.
//!
//! Each turns on the cpal feature of the same name; cpal's documentation says what each needs
//! to build.
#![forbid(unsafe_code)]

mod device;
mod error;
mod format;

pub use device::{Device, stream_config};

/// Runs the examples of the README as documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

/// cpal, re-exported for the devices that a [`Device`] is made from.
pub use cpal;
/// What plays on a [`Device`] and records from it, re-exported.
pub use tutti_audio_device;
