//! `stop` gives the renderer back, to open the next stream with.

use crate::rig::{config, play, ramp, speaker};
use std::time::Duration;
use tutti_cpal::cpal::SampleFormat;
use tutti_cpal::tutti_graph::{ChannelMap, Frame};
use tutti_cpal::{Output, Routing};
use tutti_cpal_testing::Fake;

fn front() -> Routing {
    Routing::new().connect(speaker(), 0, 0)
}

#[test]
fn the_renderer_that_comes_back_plays_on_from_its_frame() {
    let rig = play(ChannelMap::MONO, ramp(), 1, SampleFormat::F32, front());
    rig.call(&mut [0.0_f32; 100]);
    let renderer = rig.output.stop().unwrap();
    assert_eq!(rig.fake.opened(), None);
    assert_eq!(renderer.frames_rendered(), 100);

    let fake = Fake::new();
    let output = Output::open(
        &fake.device(),
        config(1),
        SampleFormat::F32,
        front(),
        renderer,
    )
    .unwrap();
    assert_eq!(output.status().next_frame, Frame::new(100));
    let mut buffer = [0.0_f32; 2];
    fake.output(&mut buffer, Duration::ZERO, Duration::ZERO);
    assert_eq!(buffer, [100.0 / 1_048_576.0, 101.0 / 1_048_576.0]);
}

#[test]
fn a_stream_that_never_called_back_gives_the_renderer_back() {
    let rig = play(ChannelMap::MONO, ramp(), 1, SampleFormat::F32, front());
    assert_eq!(rig.output.stop().unwrap().frames_rendered(), 0);
}

#[test]
fn stop_waits_for_a_backend_that_drops_the_callback_on_its_own_thread() {
    let rig = play(ChannelMap::MONO, ramp(), 1, SampleFormat::F32, front());
    rig.fake.keep_callbacks();
    rig.call(&mut [0.0_f32; 8]);
    let fake = rig.fake.clone();
    let backend = std::thread::spawn(move || {
        while fake.opened().is_some() {
            std::thread::yield_now();
        }
        fake.drop_callbacks();
    });
    let renderer = rig.output.stop().unwrap();
    assert_eq!(renderer.frames_rendered(), 8);
    backend.join().unwrap();
}
