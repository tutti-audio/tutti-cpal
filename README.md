# tutti-cpal

[![CI](https://github.com/tutti-audio/tutti-cpal/actions/workflows/ci.yml/badge.svg)](https://github.com/tutti-audio/tutti-cpal/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://github.com/tutti-audio/tutti-cpal/blob/main/Cargo.toml)

Plays a [tutti-graph](https://github.com/tutti-audio/tutti-graph) audio graph on a sound card and records into one,
through [cpal](https://github.com/RustAudio/cpal).

`Output::open` takes a `cpal::Device`, a stream configuration, a `Routing` of the graph's outputs
to the device's channels and the graph's `Renderer`. It resamples and downmixes nothing: a rate
that is not the graph's is refused. `Input::open` feeds a device into an inlet of the graph.

The `sine`, `microphone` and `unplug` examples show the three together with a graph, and
`transport` a metronome under a transport and `record` a take from a device into a file.

It builds for Linux, macOS, Windows and `wasm32-unknown-unknown` (WebAudio). On Linux it needs
the ALSA headers (`libasound2-dev pkg-config`). CI opens no sound card. The tests drive a fake
device over cpal's `custom` host.

## What belongs here

The callback between a graph and a device. Which device to open, what to do when one goes, and
the transport are the app's.

## Minimum Rust version

Rust 1.100, the toolchain `rust-toolchain.toml` pins. Raising it is a minor release.

## Releasing

The sibling crates are git dependencies until they are published, and crates.io refuses a
crate with a git dependency, so those of tutti-units, tutti-buffers, tutti-rt, tutti-graph and
tutti-nodes are published first.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/tutti-audio/tutti-cpal/blob/main/LICENSE-APACHE) or
[MIT license](https://github.com/tutti-audio/tutti-cpal/blob/main/LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
