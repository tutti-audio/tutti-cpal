//! What `Status` counts.

use crate::fake::Fake;
use crate::rig::{BLOCK, Rig, Signal, config, graph, play, ramp, speaker};
use std::sync::Arc;
use std::time::Duration;
use tutti_cpal::tutti_audio_device::StreamConfig;
use tutti_cpal::tutti_audio_device::tutti_buffers::SampleFormat;
use tutti_cpal::tutti_audio_device::tutti_graph::{
    ChannelMap, Frame, NodeKey, RenderMode, Samples,
};
use tutti_cpal::tutti_audio_device::web_time::Instant;
use tutti_cpal::tutti_audio_device::{Output, Routing};

fn mono(signal: Signal, format: SampleFormat, routing: Routing) -> Rig {
    play(ChannelMap::MONO, signal, 1, format, routing)
}

fn front() -> Routing {
    Routing::new().connect(speaker(), 0, 0)
}

#[test]
fn a_status_counts_callbacks_frames_and_their_sizes() {
    let rig = mono(ramp(), SampleFormat::F32, front());
    for length in [300, 0, 700, 100] {
        rig.call(&mut vec![0.0_f32; length]);
    }
    let status = rig.output.status();
    assert_eq!(status.callbacks, 4);
    assert_eq!(status.frames, 1100);
    assert_eq!(status.next_frame, Frame::new(1100));
    // The empty callback asked for nothing.
    assert_eq!(status.min_callback, Samples::new(100));
    assert_eq!(status.max_callback, Samples::new(700));
}

#[test]
fn before_the_first_callback_the_sizes_are_the_streams_buffer() {
    let open = |stated: Option<u32>, asked: Option<usize>| {
        let fake = Fake::new();
        if let Some(frames) = stated {
            fake.set_buffer_size(frames);
        }
        let (renderer, _graph) = graph(ChannelMap::MONO, ramp(), RenderMode::Realtime);
        let config = StreamConfig {
            buffer_size: asked.map(Samples::new),
            ..config(1)
        };
        let output = Output::open(&fake.device(), config, front(), renderer).unwrap();
        let status = output.status();
        assert_eq!(status.callbacks, 0);
        assert_eq!(status.min_callback, status.max_callback);
        status.max_callback.get()
    };
    assert_eq!(open(Some(256), Some(128)), 256);
    assert_eq!(open(None, Some(128)), 128);
    assert_eq!(open(None, None), BLOCK);
}

#[test]
fn the_earliest_frame_is_past_a_callback_that_starts_after_the_reading() {
    let rig = mono(ramp(), SampleFormat::F32, front());
    let mut buffer = vec![0.0_f32; 480];
    rig.call(&mut buffer);
    let status = rig.output.status();
    assert_eq!(
        status.earliest_frame(Samples::new(64)),
        Frame::new(480 + 64 + 480)
    );
    rig.call(&mut buffer);
    let rendered = Frame::new(rig.graph.metrics().frames_rendered());
    assert!(status.earliest_frame(Samples::ZERO) >= rendered);
}

#[test]
fn samples_clipped_on_the_way_to_an_integer_device_are_counted() {
    let signal: Signal = Arc::new(|frame, _| [0.5, 1.0, -1.0, -1.5][frame as usize % 4]);
    let rig = mono(signal, SampleFormat::I16, front());
    rig.call(&mut [0_i16; 8]);
    assert_eq!(rig.output.status().clipped, 4);
}

#[test]
fn blocks_with_a_connection_the_graph_lacks_are_counted() {
    let routing = front().connect(NodeKey::new(99), 0, 1);
    let rig = play(ChannelMap::MONO, ramp(), 2, SampleFormat::F32, routing);
    // Three blocks.
    rig.call(&mut vec![0.0_f32; (2 * BLOCK + 1) * 2]);
    assert_eq!(rig.output.status().unrouted, 3);

    let rig = mono(ramp(), SampleFormat::F32, front());
    rig.call(&mut vec![0.0_f32; 2 * BLOCK + 1]);
    assert_eq!(rig.output.status().unrouted, 0);
}

#[test]
fn a_status_states_latency_and_when_a_frame_is_heard() {
    let rig = mono(ramp(), SampleFormat::F32, front());
    let ms = Duration::from_millis;
    let mut buffer = vec![0.0_f32; 480];
    // Frame 0 is heard at 1,030 ms on the stream's clock, which reads 1,000 ms.
    rig.fake.output(&mut buffer, ms(1000), ms(1030));
    rig.fake.set_now(ms(1000));
    let before = Instant::now();
    let status = rig.output.status();
    let after = Instant::now();
    assert_eq!(status.latency, Some(ms(30)));
    let heard = status.instant_of(Frame::new(0)).unwrap();
    assert!(before + ms(30) <= heard && heard <= after + ms(30));
    assert_eq!(
        status.instant_of(Frame::new(48_000)),
        Some(heard + ms(1000))
    );
    assert_eq!(status.frame_at(heard + ms(10)), Some(Frame::new(480)));

    // A playback time before the callback's is no time.
    rig.fake.output(&mut buffer, ms(2000), ms(1999));
    let status = rig.output.status();
    assert_eq!(status.latency, None);
    assert!(status.instant_of(Frame::new(0)).is_some());
}
