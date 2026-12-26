//! A stream that stopped calling back.

use std::time::Duration;
use web_time::Instant;

/// A check that a playing stream is still asking for sound.
///
/// A device that is unplugged is usually reported as [`Event::Lost`](crate::Event::Lost). Some
/// *backends* (the libraries between this crate and a device) instead repeat errors that do not say
/// the device is gone, or report nothing and stop calling. To catch those, call
/// [`poll`](Self::poll) on a timer beside [`next_event`](crate::Output::next_event).
///
/// A paused stream does not call back either, so do not poll while paused. Start a new timer for a
/// new stream. The timer reads no clock of its own: each call is given the time.
///
/// # Examples
///
/// A stream that has made 10 callbacks and then none for half a second:
///
/// ```
/// use std::time::Duration;
/// use tutti_audio_device::StallTimer;
/// use tutti_audio_device::web_time::Instant;
///
/// let mut stall = StallTimer::new(Duration::from_millis(500));
/// let start = Instant::now();
/// assert!(!stall.poll(10, start));
/// assert!(stall.poll(10, start + Duration::from_millis(500)));
/// // A new callback starts the wait again.
/// assert!(!stall.poll(11, start + Duration::from_millis(600)));
/// assert!(!stall.poll(11, start + Duration::from_millis(1_099)));
/// assert!(stall.poll(11, start + Duration::from_millis(1_100)));
/// ```
///
/// In a program, pass [`Status::callbacks`](crate::Status::callbacks) and the current time:
///
/// ```no_run
/// use std::{thread, time::Duration};
/// use tutti_audio_device::{Output, StallTimer};
/// use tutti_audio_device::web_time::Instant;
///
/// fn wait_for_stall(output: &Output<f32>) {
///     let mut stall = StallTimer::new(Duration::from_secs(2));
///     while !stall.poll(output.status().callbacks, Instant::now()) {
///         thread::sleep(Duration::from_millis(100));
///     }
/// }
/// ```
#[derive(Clone, Debug)]
pub struct StallTimer {
    bound: Duration,
    /// The count last seen to move, and when.
    moved: Option<(u64, Instant)>,
}

impl StallTimer {
    /// Creates a timer that reports a stall after `bound` with no new callback.
    ///
    /// `bound` has to be longer than the longest buffer lasts, or a healthy stream counts as
    /// stalled.
    ///
    /// See the [type's example](Self#examples).
    #[must_use]
    pub fn new(bound: Duration) -> Self {
        Self { bound, moved: None }
    }

    /// Returns `true` if `callbacks` has not changed for the timer's bound, as of `now`.
    ///
    /// `callbacks` is [`Status::callbacks`](crate::Status::callbacks). The first call only records
    /// the count and the time. See the [type's example](Self#examples).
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
