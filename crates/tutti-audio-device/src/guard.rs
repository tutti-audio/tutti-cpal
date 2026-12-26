//! The panic guard of a callback: after a panic the callback's work is not entered again.

use crate::events::Reporter;
use tutti_rt_panic::{Fuse, Fused, Payload};

pub(crate) struct Guard {
    fuse: Fuse,
    /// Kept so that the audio thread does not free it: it goes with the callback's state.
    payload: Option<Payload>,
}

impl Guard {
    pub(crate) fn new() -> Self {
        Self {
            fuse: Fuse::new(),
            payload: None,
        }
    }

    /// Whether the work panicked.
    pub(crate) fn is_blown(&self) -> bool {
        self.fuse.is_blown()
    }

    /// Does `work` on `buffer`, which the caller has filled with `silence`. When it panics, the
    /// buffer is silenced again and the panic reported; later calls leave the buffer as it is.
    pub(crate) fn run<T: Copy>(
        &mut self,
        buffer: &mut [T],
        silence: T,
        report: &Reporter,
        work: impl FnOnce(&mut [T]),
    ) {
        match self.fuse.run(|| work(&mut *buffer)) {
            Fused::Ran(()) | Fused::Skipped => {}
            Fused::Panicked(payload) | Fused::AlsoPanicked(payload) => {
                self.payload = Some(payload);
                buffer.fill(silence);
                report.panicked();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{Event, channel};
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Waker};
    use tutti_rt_notify::Notifiers;

    #[test]
    fn a_panic_silences_the_buffer_and_the_work_is_not_entered_again() {
        let (report, events) = channel();
        let mut guard = Guard::new();
        let mut buffer = [0.0_f32; 4];
        guard.run(&mut buffer, 0.0, &report, |buffer| {
            buffer[0] = 1.0;
            panic!("in the callback");
        });
        assert_eq!(buffer, [0.0; 4]);
        assert!(guard.is_blown());
        assert!(matches!(events.next_event(), Some(Event::Panicked)));
        assert!(events.next_event().is_none());

        guard.run(&mut buffer, 0.0, &report, |buffer| buffer.fill(1.0));
        assert_eq!(buffer, [0.0; 4]);
    }

    #[test]
    fn a_panic_notifies() {
        let (notifiers, _tick) = Notifiers::new();
        let (notifier, mut listener) = notifiers.notifier();
        let mut notified = || {
            let mut cx = Context::from_waker(Waker::noop());
            pin!(listener.notified()).poll(&mut cx).is_ready()
        };
        let (report, events) = channel();
        events.notify_with(notifier);
        assert!(notified() && !notified());
        Guard::new().run(&mut [0.0_f32; 4], 0.0, &report, |_| {
            panic!("in the callback")
        });
        assert!(notified());
        assert!(matches!(events.next_event(), Some(Event::Panicked)));
    }
}
