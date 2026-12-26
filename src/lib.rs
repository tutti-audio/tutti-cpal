//! Play a tutti audio graph on a sound card, and record from a sound card into one.
//!
//! An *audio graph* is a set of sound generators and effects wired together, built with
//! [`tutti_graph`]. This crate connects a graph to real devices through [`cpal`], the Rust
//! library for sound input and output. With it you can play what a graph computes on speakers
//! or headphones, feed a microphone or a line input into a graph, find out when a device goes
//! away, and measure delays and glitches.
//!
//! Which device to use, what to do when one goes away, and when to start and stop are up to
//! your program.
//!
//! # Quick start
//!
//! This plays a tone for two seconds on the default device. It needs `tutti-nodes-oscillator`
//! and `tutti-units` beside this crate; the README has the `[dependencies]` lines.
//!
//! ```no_run
//! use std::{thread, time::Duration};
//! use tutti_cpal::cpal::traits::{DeviceTrait, HostTrait};
//! use tutti_cpal::tutti_graph::{ChannelMap, Graph, NodeKey, Port, SampleRate, Wire};
//! use tutti_cpal::{Output, Routing, cpal};
//! use tutti_nodes_oscillator::{Oscillator, OscillatorWave};
//! use tutti_units::{Amplitude, Hz};
//!
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     // The speakers or headphones the system uses by default, and settings they accept.
//!     let host = cpal::default_host();
//!     let device = host.default_output_device().ok_or("no output device")?;
//!     let supported = device.default_output_config()?;
//!     let config = supported.config();
//!
//!     // The graph has to run at the device's sample rate: `open` does not resample.
//!     let rate = SampleRate::new(f64::from(config.sample_rate)).ok_or("no sample rate")?;
//!
//!     // A graph with one node, a 440 Hz sine wave at a tenth of full volume.
//!     let parts = Graph::<f32>::builder().sample_rate(rate).build()?;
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
//!     for channel in 0..config.channels.min(2) {
//!         routing = routing.connect(speaker, 0, channel);
//!     }
//!     // Declared after `graph`, so it is dropped before it.
//!     let output = Output::open(
//!         &device,
//!         config,
//!         supported.sample_format(),
//!         routing,
//!         parts.renderer,
//!     )?;
//!     output.play()?;
//!     thread::sleep(Duration::from_secs(2));
//!     Ok(())
//! }
//! ```
//!
//! # Which type do you need?
//!
//! **To play a graph**, open an [`Output`] with a device and the graph's
//! [`Renderer`](tutti_graph::Renderer), the part that computes the sound. A [`Routing`] says
//! which of the graph's outputs plays on which speaker.
//!
//! **To record from a device**, or to run a microphone through effects, open an [`Input`]. It
//! pushes what the device records into an *inlet*, a node of [`tutti_nodes_inlet`] through
//! which sound from outside enters a graph.
//!
//! **To move to another device**, call [`Output::stop`], which returns the renderer, and open a
//! new `Output` with it. If opening fails, the [`OpenError`] gives the renderer back too.
//!
//! **To find out that a device is gone**, read [`Output::next_event`], which returns an
//! [`Event`]. Add a [`StallTimer`] for audio systems that stop without saying so. To be woken
//! instead of asking on a timer, use [`Output::with_notify`].
//!
//! **To measure the stream** (delay, load, lost sound), read [`Output::status`] for a
//! [`Status`] and [`Input::status`] for an [`InputStatus`].
//!
//! **To line something up with what is heard**, such as a cursor on screen or a change of
//! tempo, use [`Status::instant_of`], [`Status::frame_at`] and [`Status::earliest_frame`].
//!
//! # Sample rates and channels
//!
//! A stream runs at the graph's sample rate (frames per second, where a *frame* is one value
//! for every channel). A device with another rate is an error at
//! [`Output::open`], and [`Output::open_resampled`] converts for it. The crate mixes no channels:
//! that is done by nodes in the graph.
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
//! # Platforms
//!
//! Linux, macOS, Windows and web browsers (`wasm32-unknown-unknown`, through WebAudio).
//! Building on Linux needs the ALSA headers (`libasound2-dev` and `pkg-config` on Debian and
//! Ubuntu). The crate needs `std` and a target with native 64-bit atomics.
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

#[cfg(not(target_has_atomic = "64"))]
compile_error!(
    "tutti-cpal needs native 64-bit atomics: it runs a graph in a device's callback and \
     reads its counts from another thread. There is no pure form of it: code with no audio \
     thread calls Renderer::render itself."
);

mod error;
mod events;
mod format;
mod guard;
mod home;
mod input;
mod output;
mod resampler;
mod routing;
mod stall;
mod status;

pub use error::{OpenError, OpenErrorKind, StopError};
pub use events::Event;
pub use format::is_supported;
pub use input::Input;
pub use output::Output;
pub use routing::Routing;
pub use stall::StallTimer;
pub use status::{InputStatus, Status};

/// Runs the examples of the README as documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

/// cpal, re-exported for the devices, hosts and stream settings this crate takes.
pub use cpal;
/// [`Sample`](rubato::Sample), the second bound of the float of [`Output::open_resampled`],
/// re-exported.
pub use rubato;
/// The channel counts and sample formats this crate builds on, re-exported.
pub use tutti_buffers;
/// The audio graph, re-exported for the `Renderer`, node keys and units this crate takes.
pub use tutti_graph;
/// The inlet nodes, re-exported for the `InletWriter` an [`Input`] pushes into.
pub use tutti_nodes_inlet;
/// Wake-ups from the audio thread, re-exported for the `Notifier` a stream takes.
pub use tutti_rt_notify;
/// Clocks that also work in a web page, re-exported for the `Instant` this crate takes.
pub use web_time;
