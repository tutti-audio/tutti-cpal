//! What a stream reports.

use crate::fake::Fake;
use crate::rig::{Rig, Signal, play, ramp, speaker};
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Waker};
use tutti_cpal::cpal::{Error, ErrorKind};
use tutti_cpal::tutti_audio_device::tutti_buffers::SampleFormat;
use tutti_cpal::tutti_audio_device::tutti_graph::ChannelMap;
use tutti_cpal::tutti_audio_device::{DeviceErrorKind, Event, Routing};
use tutti_rt_notify::{Listener, Notifiers};

fn front() -> Routing {
    Routing::new().connect(speaker(), 0, 0)
}

fn kind(event: Option<Event>) -> (bool, DeviceErrorKind) {
    match event {
        Some(Event::Lost(error)) => (true, error.kind()),
        Some(Event::Notice(error)) => (false, error.kind()),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_error_is_a_loss_a_notice_or_a_counted_xrun() {
    let rig = play(ChannelMap::MONO, ramp(), 1, SampleFormat::F32, front());
    assert!(rig.output.next_event().is_none());
    for (error, lost) in [
        (ErrorKind::DeviceNotAvailable, DeviceErrorKind::NotAvailable),
        (ErrorKind::StreamInvalidated, DeviceErrorKind::Invalidated),
        (
            ErrorKind::HostUnavailable,
            DeviceErrorKind::SystemNotAvailable,
        ),
    ] {
        rig.fake.error(Error::new(error));
        assert_eq!(kind(rig.output.next_event()), (true, lost));
    }
    for (error, notice) in [
        (ErrorKind::DeviceChanged, DeviceErrorKind::Moved),
        (ErrorKind::RealtimeDenied, DeviceErrorKind::RealtimeDenied),
        (ErrorKind::BackendError, DeviceErrorKind::Other),
    ] {
        rig.fake.error(Error::new(error));
        assert_eq!(kind(rig.output.next_event()), (false, notice));
    }
    rig.fake.error(Error::new(ErrorKind::Xrun));
    rig.fake.error(Error::new(ErrorKind::Xrun));
    assert!(rig.output.next_event().is_none());
    let status = rig.output.status();
    assert_eq!((status.xruns, status.events_lost), (2, 0));
}

#[test]
fn a_flood_of_notices_does_not_hide_the_loss() {
    let rig = play(ChannelMap::MONO, ramp(), 1, SampleFormat::F32, front());
    for _ in 0..100 {
        rig.fake.error(Error::new(ErrorKind::BackendError));
    }
    rig.fake.error(Error::new(ErrorKind::DeviceNotAvailable));
    assert_eq!(rig.output.status().events_lost, 100 - 16);
    assert_eq!(
        kind(rig.output.next_event()),
        (true, DeviceErrorKind::NotAvailable)
    );
}

/// An xrun, a reroute and a loss from the thread that renders, inside the data callback.
#[test]
fn an_error_from_inside_the_data_callback_is_taken_without_allocating() {
    let fake = Fake::new();
    let inside = fake.clone();
    let signal: Signal = Arc::new(move |frame, _| {
        if frame == 0 {
            for kind in [
                ErrorKind::Xrun,
                ErrorKind::DeviceChanged,
                ErrorKind::DeviceNotAvailable,
            ] {
                inside.error(Error::new(kind));
            }
        }
        0.0
    });
    let rig = crate::rig::play_on(
        fake,
        ChannelMap::MONO,
        signal,
        1,
        SampleFormat::F32,
        front(),
    );
    let mut buffer = [0.0_f32; 64];
    assert_no_alloc::assert_no_alloc(|| rig.call(&mut buffer));
    assert_eq!(rig.output.status().xruns, 1);
    assert_eq!(
        kind(rig.output.next_event()),
        (true, DeviceErrorKind::NotAvailable)
    );
    assert_eq!(
        kind(rig.output.next_event()),
        (false, DeviceErrorKind::Moved)
    );
}

/// Whether `listener` was notified since it was last asked.
fn notified(listener: &mut Listener) -> bool {
    let mut cx = Context::from_waker(Waker::noop());
    pin!(listener.notified()).poll(&mut cx).is_ready()
}

#[test]
fn a_report_notifies_and_an_xrun_does_not() {
    let (notifiers, _tick) = Notifiers::new();
    let (notifier, mut listener) = notifiers.notifier();
    let Rig { output, fake, .. } = play(ChannelMap::MONO, ramp(), 1, SampleFormat::F32, front());
    // Reported before there is a notifier.
    fake.error(Error::new(ErrorKind::DeviceChanged));
    let output = output.with_notify(notifier);
    assert!(notified(&mut listener));
    assert!(output.next_event().is_some());
    fake.error(Error::new(ErrorKind::Xrun));
    assert!(!notified(&mut listener));
    fake.error(Error::new(ErrorKind::DeviceNotAvailable));
    assert!(notified(&mut listener));
    assert!(output.next_event().is_some());
    assert!(!output.is_closed());
}

#[test]
fn a_report_notifies_without_allocating() {
    let (notifiers, _tick) = Notifiers::new();
    let (notifier, mut listener) = notifiers.notifier();
    let Rig { output, fake, .. } = play(ChannelMap::MONO, ramp(), 1, SampleFormat::F32, front());
    let _output = output.with_notify(notifier);
    assert!(notified(&mut listener));
    let error = Error::new(ErrorKind::DeviceNotAvailable);
    assert_no_alloc::assert_no_alloc(|| fake.error(error));
    assert!(notified(&mut listener));
}

#[test]
#[should_panic(expected = "a notifier already")]
fn a_second_notifier_panics() {
    let (notifiers, _tick) = Notifiers::new();
    let Rig { output, .. } = play(ChannelMap::MONO, ramp(), 1, SampleFormat::F32, front());
    let output = output.with_notify(notifiers.notifier().0);
    let _ = output.with_notify(notifiers.notifier().0);
}

#[test]
fn a_stream_is_closed_once_its_callbacks_are_gone_and_keeps_its_last_report() {
    let (notifiers, _tick) = Notifiers::new();
    let (notifier, mut listener) = notifiers.notifier();
    let Rig { output, fake, .. } = play(ChannelMap::MONO, ramp(), 1, SampleFormat::F32, front());
    let output = output.with_notify(notifier);
    fake.error(Error::new(ErrorKind::DeviceNotAvailable));
    assert!(notified(&mut listener));
    assert!(!output.is_closed());
    fake.drop_callbacks();
    assert!(notified(&mut listener), "closing notifies");
    assert!(output.is_closed());
    assert_eq!(
        kind(output.next_event()),
        (true, DeviceErrorKind::NotAvailable)
    );
    assert!(output.next_event().is_none());
}
