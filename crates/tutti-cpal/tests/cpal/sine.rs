//! The graph of the `sine` and `unplug` examples.

#[path = "../../examples/sine/patch.rs"]
mod patch;

use patch::{Patch, SPEAKER, patch};
use tutti_cpal::tutti_audio_device::tutti_graph::{SampleRate, Samples};

#[test]
fn a_440_hz_sine_at_minus_40_dbfs_reaches_the_speakers() {
    let Patch {
        mut renderer,
        graph,
    } = patch(SampleRate::HZ_48000).unwrap();
    // A second.
    let mut heard = vec![0.0_f32; 48_000];
    renderer.render(Samples::new(48_000), |offset, key, planes| {
        assert_eq!(key, SPEAKER);
        let plane = planes.plane(0);
        heard[offset.get()..][..plane.len()].copy_from_slice(plane);
    });
    let peak = heard.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
    assert!((peak - 0.01).abs() < 0.0001, "{peak}");
    let rising = heard.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0);
    let cycles = rising.count();
    assert!((439..=440).contains(&cycles), "{cycles}");
    drop(renderer);
    drop(graph);
}
