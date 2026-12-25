# tutti-cpal

Plays a [tutti](https://github.com/tutti-audio/tutti-graph) audio graph on a sound card, through
[cpal](https://github.com/RustAudio/cpal).

`Output::open` takes a `cpal::Device`, a stream configuration, a `Routing` of the graph's outputs
to the device's channels and the graph's `Renderer`. It resamples and downmixes nothing: a rate
that is not the graph's is refused. `Input::open` feeds a device into an inlet of the graph.
Which device to open, and what to do when it goes, is the app's.

The `sine`, `microphone` and `unplug` examples show the three together with a graph, and
`transport` a metronome under a transport and `record` a take from a device into a file.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
