//! A stream that does not open says why and gives the renderer back.

use crate::fake::Fake;
use crate::rig::{config, graph, ramp, speaker};
use std::time::Duration;
use tutti_cpal::cpal::{self, ErrorKind};
use tutti_cpal::tutti_audio_device::tutti_buffers::ChannelCount;
use tutti_cpal::tutti_audio_device::tutti_graph::{ChannelMap, RenderMode, Renderer, SampleRate};
use tutti_cpal::tutti_audio_device::{
    DeviceErrorKind, OpenError, OpenErrorKind, Output, Routing, StreamConfig,
};

fn open(
    fake: &Fake,
    config: StreamConfig,
    routing: Routing,
    renderer: Renderer<f32>,
) -> Result<Output<f32>, OpenError<Renderer<f32>>> {
    Output::open(&fake.device(), config, routing, renderer)
}

/// Opens with one thing wrong: the reason, and the renderer that came back.
fn refused(
    fake: &Fake,
    mode: RenderMode,
    config_of: StreamConfig,
    routing: Routing,
) -> (OpenErrorKind, Renderer<f32>) {
    let (renderer, _graph) = graph(ChannelMap::MONO, ramp(), mode);
    let error = open(fake, config_of, routing, renderer).unwrap_err();
    assert_eq!(fake.opened(), None);
    let kind = match error.kind() {
        OpenErrorKind::Offline => OpenErrorKind::Offline,
        OpenErrorKind::Twice(channel) => OpenErrorKind::Twice(*channel),
        OpenErrorKind::Channel { channel, channels } => OpenErrorKind::Channel {
            channel: *channel,
            channels: *channels,
        },
        OpenErrorKind::Rate { device, graph } => OpenErrorKind::Rate {
            device: *device,
            graph: *graph,
        },
        OpenErrorKind::Device(error) => OpenErrorKind::Device(error.clone()),
        other => panic!("{other}"),
    };
    (kind, error.into_inner())
}

/// The renderer of a refused open opens a stream that plays.
fn plays(renderer: Renderer<f32>) {
    let fake = Fake::new();
    let routing = Routing::new().connect(speaker(), 0, 0);
    let output = open(&fake, config(1), routing, renderer).unwrap();
    let mut buffer = [9.0_f32; 2];
    fake.output(&mut buffer, Duration::ZERO, Duration::ZERO);
    drop(output);
    assert_eq!(buffer, [0.0, 1.0 / 1_048_576.0]);
}

#[test]
fn an_offline_renderer_is_refused() {
    let fake = Fake::new();
    let (kind, renderer) = refused(&fake, RenderMode::Offline, config(1), Routing::new());
    assert!(matches!(kind, OpenErrorKind::Offline));
    assert_eq!(renderer.config().mode(), RenderMode::Offline);
}

#[test]
fn a_rate_other_than_the_graphs_is_refused() {
    let fake = Fake::new();
    let other = StreamConfig {
        sample_rate: SampleRate::HZ_44100,
        ..config(1)
    };
    let (kind, renderer) = refused(&fake, RenderMode::Realtime, other, Routing::new());
    assert!(matches!(
        kind,
        OpenErrorKind::Rate { device, graph }
            if (device, graph) == (SampleRate::HZ_44100, SampleRate::HZ_48000)
    ));
    plays(renderer);
}

#[test]
fn a_device_channel_that_does_not_exist_is_refused() {
    let fake = Fake::new();
    let routing = Routing::new().connect(speaker(), 0, 2);
    let (kind, renderer) = refused(&fake, RenderMode::Realtime, config(2), routing);
    assert!(matches!(
        kind,
        OpenErrorKind::Channel {
            channel: 2,
            channels: ChannelCount::STEREO
        }
    ));
    plays(renderer);
}

#[test]
fn two_connections_to_one_device_channel_are_refused() {
    let fake = Fake::new();
    let routing = Routing::new()
        .connect(speaker(), 0, 1)
        .connect(speaker(), 0, 1);
    let (kind, renderer) = refused(&fake, RenderMode::Realtime, config(2), routing);
    assert!(matches!(kind, OpenErrorKind::Twice(1)));
    plays(renderer);
}

#[test]
fn a_stream_cpal_refuses_gives_the_renderer_back() {
    let fake = Fake::new();
    fake.refuse(ErrorKind::DeviceBusy);
    let (kind, renderer) = refused(&fake, RenderMode::Realtime, config(1), Routing::new());
    assert!(matches!(
        kind,
        OpenErrorKind::Device(error) if error.kind() == DeviceErrorKind::Busy
    ));
    plays(renderer);
}

#[test]
fn a_stream_opens_stopped_and_play_and_pause_reach_it() {
    let fake = Fake::new();
    let (renderer, _graph) = graph(ChannelMap::MONO, ramp(), RenderMode::Realtime);
    let output = open(&fake, config(1), Routing::new(), renderer).unwrap();
    assert_eq!(
        fake.opened(),
        Some((
            cpal::StreamConfig {
                channels: 1,
                sample_rate: 48_000,
                buffer_size: cpal::BufferSize::Default,
            },
            cpal::SampleFormat::F32
        ))
    );
    assert!(!fake.is_playing());
    output.play().unwrap();
    assert!(fake.is_playing());
    output.pause().unwrap();
    assert!(!fake.is_playing());
    fake.output(&mut [0.0_f32; 1], Duration::ZERO, Duration::ZERO);
    drop(output);
    assert_eq!(fake.opened(), None);
}
