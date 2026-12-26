# tutti-audio-device

[![CI](https://github.com/tutti-audio/tutti-audio-device/actions/workflows/ci.yml/badge.svg)](https://github.com/tutti-audio/tutti-audio-device/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://github.com/tutti-audio/tutti-audio-device/blob/main/Cargo.toml)

These crates connect a tutti audio graph to the sound card: they play what the graph computes, and
record from a microphone into it. They run on Linux, macOS, Windows and in web browsers.

| Looking for | Use |
|---|---|
| speakers, headphones and microphones of the system | [`tutti-cpal`](crates/tutti-cpal) |
| playing, recording and device events, for any kind of device | [`tutti-audio-device`](crates/tutti-audio-device) |

Most programs start with [`tutti-cpal`](crates/tutti-cpal), whose page has a program that plays a
tone. It brings `tutti-audio-device` along.

To work on the crates, see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/tutti-audio/tutti-audio-device/blob/main/LICENSE-APACHE) or
[MIT license](https://github.com/tutti-audio/tutti-audio-device/blob/main/LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
