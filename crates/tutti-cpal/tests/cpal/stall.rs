//! `StallTimer` over constructed instants.

use std::time::Duration;
use tutti_cpal::tutti_audio_device::StallTimer;
use tutti_cpal::tutti_audio_device::web_time::Instant;

#[test]
fn a_stream_has_stalled_when_its_count_has_not_moved_for_the_bound() {
    let ms = Duration::from_millis;
    let start = Instant::now();
    let mut stall = StallTimer::new(ms(500));
    // The first poll takes note, whatever the count.
    assert!(!stall.poll(0, start));
    assert!(!stall.poll(0, start + ms(499)));
    assert!(stall.poll(0, start + ms(500)));
    assert!(stall.poll(0, start + ms(900)));
    // It moves again, and the bound counts from there.
    assert!(!stall.poll(1, start + ms(1000)));
    assert!(!stall.poll(1, start + ms(1499)));
    assert!(stall.poll(1, start + ms(1500)));
}
