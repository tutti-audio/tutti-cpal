//! The callback allocates and frees nothing, from its first call.

use crate::rig::{play, ramp, speaker};
use tutti_cpal::tutti_audio_device::Routing;
use tutti_cpal::tutti_audio_device::tutti_buffers::ChannelCount;
use tutti_cpal::tutti_audio_device::tutti_buffers::SampleFormat;
use tutti_cpal::tutti_audio_device::tutti_graph::ChannelMap;

#[test]
fn a_callback_does_not_allocate_or_free() {
    let routing = Routing::straight(speaker(), ChannelCount::STEREO);
    let mut rig = play(ChannelMap::STEREO, ramp(), 2, SampleFormat::I16, routing);
    let mut buffer = vec![0_i16; 2 * 1200];
    assert_no_alloc::assert_no_alloc(|| rig.call(&mut buffer));
    // A commit is adopted in the next callback.
    rig.graph.commit().unwrap();
    assert_no_alloc::assert_no_alloc(|| rig.call(&mut buffer));
    rig.graph.reclaim();
    drop(rig.output);
}
