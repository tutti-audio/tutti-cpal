//! The `microphone` example's graph.

#[path = "../../examples/microphone/patch.rs"]
mod patch;

use patch::{Patch, SPEAKER, patch};
use tutti_cpal::tutti_audio_device::tutti_buffers::Interleaved;
use tutti_cpal::tutti_audio_device::tutti_graph::{SampleRate, Samples};

#[test]
fn the_microphone_reaches_the_speakers_20_db_down() {
    let Patch {
        mut renderer,
        graph,
        mut writer,
        inlet: _,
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

// Callbacks of 1000 frames each way, the microphone's clock 1000 ppm slow: what the patch says
// its inlet is enough for.
#[test]
fn callbacks_of_1000_frames_each_way_never_run_the_inlet_dry() {
    let Patch {
        mut renderer,
        graph,
        mut writer,
        inlet,
    } = patch(SampleRate::HZ_48000).unwrap();
    let mut heard = 0.0_f32;
    for _ in 0..480 {
        writer.push(Interleaved::mono(&[0.5; 999])).unwrap();
        renderer.render(Samples::new(1000), |_, _, planes| {
            heard = planes.plane(0).iter().fold(heard, |peak, s| peak.max(*s));
        });
    }
    assert_eq!(inlet.losses().lost, 0);
    // It did play: it was not waiting to start all along.
    assert!(heard > 0.04, "{heard}");
    drop(renderer);
    drop(graph);
}
