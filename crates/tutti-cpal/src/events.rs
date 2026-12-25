//! What a stream reports, from whichever thread the backend reports it on, to the control side.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use tutti_rt_metrics::SharedCounter;

/// The notices kept until the app reads them.
const NOTICES: usize = 16;

/// Something a stream reported.
#[derive(Debug)]
#[non_exhaustive]
pub enum Event {
    /// The stream is over and must be opened again: its device is gone, its configuration no
    /// longer holds or its host is gone. Reported once.
    Lost(cpal::Error),
    /// The stream goes on: it was rerouted, refused real-time priority, or the backend had an
    /// error it does not class.
    Notice(cpal::Error),
    /// The callback panicked. It writes silence from here on.
    Panicked,
}

/// The sending side. Every send is bounded and waits for nothing: the error callback can run on
/// the audio thread.
#[derive(Clone)]
pub(crate) struct Report {
    lost: SyncSender<cpal::Error>,
    notices: SyncSender<cpal::Error>,
    shared: Shared,
}

/// The counts and the flag both sides read.
#[derive(Clone)]
struct Shared {
    panicked: Arc<AtomicBool>,
    xruns: SharedCounter<u64>,
    events_lost: SharedCounter<u64>,
}

/// The control side.
pub(crate) struct Events {
    lost: Receiver<cpal::Error>,
    notices: Receiver<cpal::Error>,
    shared: Shared,
}

pub(crate) fn channel() -> (Report, Events) {
    // A slot of its own for the loss, so that notices cannot crowd it out.
    let (lost_sender, lost) = sync_channel(1);
    let (notice_sender, notices) = sync_channel(NOTICES);
    let shared = Shared {
        panicked: Arc::new(AtomicBool::new(false)),
        xruns: SharedCounter::new(),
        events_lost: SharedCounter::new(),
    };
    let report = Report {
        lost: lost_sender,
        notices: notice_sender,
        shared: shared.clone(),
    };
    let events = Events {
        lost,
        notices,
        shared,
    };
    (report, events)
}

impl Report {
    /// Takes an error of the backend. An error that is not queued is dropped here, which frees
    /// the message the backend made for it on the thread that made it.
    pub(crate) fn error(&self, error: cpal::Error) {
        use cpal::ErrorKind;
        let queue = match error.kind() {
            ErrorKind::Xrun => {
                self.shared.xruns.add(1);
                return;
            }
            ErrorKind::DeviceNotAvailable
            | ErrorKind::StreamInvalidated
            | ErrorKind::HostUnavailable => &self.lost,
            _ => &self.notices,
        };
        if queue.try_send(error).is_err() {
            self.shared.events_lost.add(1);
        }
    }

    /// The callback panicked.
    pub(crate) fn panicked(&self) {
        self.shared.panicked.store(true, Ordering::Release);
    }
}

impl Events {
    /// A panic, then the loss of the stream, then the oldest notice.
    pub(crate) fn try_recv(&self) -> Result<Event, TryRecvError> {
        if self.shared.panicked.swap(false, Ordering::Acquire) {
            return Ok(Event::Panicked);
        }
        if let Ok(error) = self.lost.try_recv() {
            return Ok(Event::Lost(error));
        }
        self.notices.try_recv().map(Event::Notice)
    }

    pub(crate) fn xruns(&self) -> u64 {
        self.shared.xruns.get()
    }

    pub(crate) fn events_lost(&self) -> u64 {
        self.shared.events_lost.get()
    }
}
