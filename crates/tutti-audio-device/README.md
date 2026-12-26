# tutti-audio-device

[![CI](https://github.com/tutti-audio/tutti-audio-device/actions/workflows/ci.yml/badge.svg)](https://github.com/tutti-audio/tutti-audio-device/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://github.com/tutti-audio/tutti-audio-device/blob/main/Cargo.toml)

tutti-audio-device lets a Rust program play an audio graph on a sound device, and record from one
into a graph. An audio graph is a set of sound generators and effects wired together.

* Play a graph, also on a device with another sample rate.
* Feed a microphone or line input into the graph.
* Find out when a device is gone, and carry on with another one.
* Measure the delay and the glitches, and line up what is on screen with what is heard.
* Support a new kind of device by implementing two small traits.

The sound cards of Linux, macOS, Windows and web browsers are in
[tutti-cpal](https://github.com/tutti-audio/tutti-audio-device/tree/main/crates/tutti-cpal). Its page has a
program to start from.

## Example

This plays on any device until the device is gone, and returns what plays, for the next one:

```rust,no_run
use std::{thread, time::Duration};
use tutti_audio_device::tutti_graph::Renderer;
use tutti_audio_device::{Event, Output, OutputDevice, Routing};

fn play(
    device: &impl OutputDevice,
    routing: Routing,
    renderer: Renderer<f32>,
) -> Result<Renderer<f32>, Box<dyn std::error::Error>> {
    let config = device.output_config(None)?;
    let output = Output::open_resampled(device, config, routing, renderer)?;
    output.play()?;
    println!("playing on {device}");
    while !matches!(output.next_event(), Some(Event::Lost(_) | Event::Panicked)) {
        thread::sleep(Duration::from_millis(100));
    }
    Ok(output.stop()?)
}
```

## More

* `cargo doc --open` shows the documentation of every type. The page of `OutputDevice` has a whole
  device of one's own.
* Needs Rust 1.100 or newer.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/tutti-audio/tutti-audio-device/blob/main/LICENSE-APACHE) or
[MIT license](https://github.com/tutti-audio/tutti-audio-device/blob/main/LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
