//! What plays on which device channel, at any callback length.

use crate::rig::{Signal, play, ramp, speaker};
use std::sync::Arc;
use tutti_cpal::tutti_audio_device::Routing;
use tutti_cpal::tutti_audio_device::tutti_buffers::ChannelCount;
use tutti_cpal::tutti_audio_device::tutti_buffers::SampleFormat;
use tutti_cpal::tutti_audio_device::tutti_graph::{ChannelMap, NodeKey};

#[test]
fn a_connection_names_both_channels_and_the_rest_of_the_device_is_silent() {
    // Graph channel 0 on device channel 2 and graph channel 1 on device channel 0.
    let routing = Routing::new()
        .connect(speaker(), 0, 2)
        .connect(speaker(), 1, 0);
    let rig = play(ChannelMap::STEREO, ramp(), 4, SampleFormat::F32, routing);
    // Nothing of what was in the device's buffer before stays.
    let mut buffer = [9.0_f32; 3 * 4];
    rig.call(&mut buffer);
    let step = 1.0 / 1_048_576.0;
    #[rustfmt::skip]
    let expected = [
        0.125,            0.0, 0.0,        0.0,
        0.125 + step,     0.0, step,       0.0,
        0.125 + 2.0*step, 0.0, 2.0 * step, 0.0,
    ];
    assert_eq!(buffer, expected);
}

#[test]
fn a_straight_routing_takes_each_channel_to_its_own() {
    let routing = Routing::straight(speaker(), ChannelCount::STEREO);
    let rig = play(ChannelMap::STEREO, ramp(), 2, SampleFormat::F32, routing);
    let mut buffer = [9.0_f32; 2 * 2];
    rig.call(&mut buffer);
    let step = 1.0 / 1_048_576.0;
    assert_eq!(buffer, [0.0, 0.125, step, 0.125 + step]);
}

#[test]
fn an_unused_unsigned_channel_is_at_mid_scale() {
    let signal: Signal = Arc::new(|_, _| 0.5);
    let routing = Routing::new().connect(speaker(), 0, 0);
    let rig = play(ChannelMap::MONO, signal, 2, SampleFormat::U8, routing);
    let mut buffer = [0_u8; 4];
    rig.call(&mut buffer);
    assert_eq!(buffer, [192, 128, 192, 128]);
}

#[test]
fn a_connection_to_an_output_or_channel_the_graph_lacks_plays_silence() {
    let routing = Routing::new()
        .connect(NodeKey::new(99), 0, 0)
        .connect(speaker(), 5, 1);
    let rig = play(ChannelMap::MONO, ramp(), 2, SampleFormat::F32, routing);
    let mut buffer = [9.0_f32; 8];
    rig.call(&mut buffer);
    assert_eq!(buffer, [0.0; 8]);
}

#[test]
fn callbacks_of_any_length_play_the_graph_frame_by_frame() {
    let routing = Routing::straight(speaker(), ChannelCount::STEREO);
    let rig = play(ChannelMap::STEREO, ramp(), 2, SampleFormat::F32, routing);
    let signal = ramp();
    let mut frame = 0;
    for length in [1, 511, 512, 8193, 1] {
        let mut buffer = vec![9.0_f32; length * 2];
        rig.call(&mut buffer);
        for (i, played) in buffer.as_chunks::<2>().0.iter().enumerate() {
            let at = frame + i as u64;
            assert_eq!(*played, [signal(at, 0), signal(at, 1)], "frame {at}");
        }
        frame += length as u64;
    }
}
