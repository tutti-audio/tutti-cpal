//! Play a tutti audio graph on a sound card, and record from a sound card into one.
//!
//! An *audio graph* is a set of sound generators and effects wired together, built with
//! [`tutti_graph`]. This crate connects a graph to a device, such as speakers or a microphone. It
//! works with any device that implements [`OutputDevice`] or [`InputDevice`]. The devices of Linux,
//! macOS, Windows and web browsers are in `tutti-cpal`.
//!
//! Which device to use, what to do when one goes away, and when to start and stop are up to
//! your program.
//!
//! # Quick start
//!
//! This plays a graph on a device until the device is gone:
//!
//! ```no_run
//! use std::{thread, time::Duration};
//! use tutti_audio_device::tutti_graph::Renderer;
//! use tutti_audio_device::{Event, Output, OutputDevice, Routing};
//!
//! fn play(
//!     device: &impl OutputDevice,
//!     routing: Routing,
//!     renderer: Renderer<f32>,
//! ) -> Result<Renderer<f32>, Box<dyn std::error::Error>> {
//!     let config = device.output_config(None)?;
//!     let output = Output::open_resampled(device, config, routing, renderer)?;
//!     output.play()?;
//!     println!("playing on {device}");
//!     while !matches!(output.next_event(), Some(Event::Lost(_) | Event::Panicked)) {
//!         thread::sleep(Duration::from_millis(100));
//!     }
//!     // The renderer goes on where it was, on the next device.
//!     Ok(output.stop()?)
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
//! **To support another kind of device**, implement [`OutputDevice`] or [`InputDevice`], and
//! [`Stream`]. The device calls [`OutputCallback::render`] or [`InputCallback::capture`], and tells
//! a [`Reporter`] what goes wrong.
//!
//! # Sample rates and channels
//!
//! A graph has one sample rate (frames per second, where a *frame* is one value
//! for every channel). A device with another rate is an error at
//! [`Output::open`], and [`Output::open_resampled`] converts for it. The crate mixes no channels:
//! that is done by nodes in the graph.
//!
//! # Platforms
//!
//! The crate needs `std` and a target with native 64-bit atomics.
#![forbid(unsafe_code)]

#[cfg(not(target_has_atomic = "64"))]
compile_error!(
    "tutti-audio-device needs native 64-bit atomics: it runs a graph in a device's callback and \
     reads its counts from another thread. There is no pure form of it: code with no audio \
     thread calls Renderer::render itself."
);

mod device;
mod error;
mod events;
mod guard;
mod home;
mod input;
mod output;
mod resampler;
mod routing;
mod stall;
mod status;

pub use device::{InputDevice, OutputDevice, Stream, StreamConfig};
pub use error::{DeviceError, DeviceErrorKind, OpenError, OpenErrorKind, StopError};
pub use events::{Event, Reporter};
pub use input::{Input, InputCallback, InputTime};
pub use output::{Output, OutputCallback, OutputTime};
pub use routing::Routing;
pub use stall::StallTimer;
pub use status::{InputStatus, Status};

/// Runs the examples of the README as documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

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
