//! A stream that stopped calling back.

use std::time::Duration;
use web_time::Instant;

/// Says when a playing stream has stopped calling back. Some backends repeat errors without
/// naming the loss of the device, or report nothing at all; an app that polls this beside
/// [`next_event`](crate::Output::next_event) sees the loss either way.
///
/// It reads no clock: each poll is given the time. A paused stream does not call back, so do not
/// poll while paused, and start a new timer for a new stream.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_cpal::StallTimer;
/// use tutti_cpal::web_time::Instant;
///
/// let mut stall = StallTimer::new(Duration::from_millis(500));
/// let start = Instant::now();
/// assert!(!stall.poll(10, start));
/// assert!(stall.poll(10, start + Duration::from_millis(500)));
/// ```
#[derive(Clone, Debug)]
pub struct StallTimer {
    bound: Duration,
    /// The count last seen to move, and when.
    moved: Option<(u64, Instant)>,
}

impl StallTimer {
    /// A timer for a stream that stalls when it does not call back for `bound`. It has to be
    /// longer than the longest buffer lasts.
    #[must_use]
    pub fn new(bound: Duration) -> Self {
        Self { bound, moved: None }
    }

    /// True once `callbacks` ([`Status::callbacks`](crate::Status::callbacks)) has not moved
    /// for the bound, as of `now`. The first poll only takes note.
    pub fn poll(&mut self, callbacks: u64, now: Instant) -> bool {
        match self.moved {
            Some((seen, since)) if seen == callbacks => {
                now.saturating_duration_since(since) >= self.bound
            }
            _ => {
                self.moved = Some((callbacks, now));
                false
            }
        }
    }
}
