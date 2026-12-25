//! The panic guard of a callback: after a panic the callback's work is not entered again.

use crate::events::Report;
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
        report: &Report,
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
        assert!(matches!(events.try_recv(), Ok(Event::Panicked)));
        assert!(events.try_recv().is_err());

        guard.run(&mut buffer, 0.0, &report, |buffer| buffer.fill(1.0));
        assert_eq!(buffer, [0.0; 4]);
    }
}
