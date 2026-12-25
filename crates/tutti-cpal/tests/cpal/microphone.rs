//! The `microphone` example's graph.

#[path = "../../examples/microphone/patch.rs"]
mod patch;

use patch::{Patch, SPEAKER, patch};
use tutti_cpal::tutti_buffers::Interleaved;
use tutti_cpal::tutti_graph::{SampleRate, Samples};

#[test]
fn the_microphone_reaches_the_speakers_20_db_down() {
    let Patch {
        mut renderer,
        graph,
        mut writer,
    } = patch(SampleRate::HZ_48000).unwrap();
    writer.push(Interleaved::mono(&[0.5; 4096])).unwrap();
    let mut heard = vec![0.0_f32; 1024];
    renderer.render(Samples::new(1024), |offset, key, planes| {
        assert_eq!(key, SPEAKER);
        let plane = planes.plane(0);
        heard[offset.get()..][..plane.len()].copy_from_slice(plane);
    });
    // Past the resampler's window.
    let level = heard[1000];
    assert!((level - 0.05).abs() < 0.001, "{level}");
    drop(renderer);
    drop(graph);
}
