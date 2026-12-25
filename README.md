# tutti-cpal

[![CI](https://github.com/tutti-audio/tutti-cpal/actions/workflows/ci.yml/badge.svg)](https://github.com/tutti-audio/tutti-cpal/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](Cargo.toml)

Playing a [tutti-graph](https://github.com/tutti-audio/tutti-graph) audio graph on a sound card,
through [cpal](https://github.com/RustAudio/cpal).

The crate is under [`crates/`](crates), with its own README:

- [`tutti-cpal`](crates/tutti-cpal): a graph on an output device, and a device into the graph.

[`testing/`](testing) is a fake device over cpal's `custom` host, for the tests. It is not
published.

It builds for Linux, macOS, Windows and `wasm32-unknown-unknown` (WebAudio). On Linux it needs
the ALSA headers (`libasound2-dev pkg-config`). CI opens no sound card.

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

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
