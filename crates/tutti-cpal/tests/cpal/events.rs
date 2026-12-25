//! What a stream reports.

use crate::rig::{Signal, play, ramp, speaker};
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;
use tutti_cpal::cpal::{Error, ErrorKind, SampleFormat};
use tutti_cpal::tutti_graph::ChannelMap;
use tutti_cpal::{Event, Routing};
use tutti_cpal_testing::Fake;

fn front() -> Routing {
    Routing::new().connect(speaker(), 0, 0)
}

fn kind(event: Result<Event, TryRecvError>) -> (bool, ErrorKind) {
    match event {
        Ok(Event::Lost(error)) => (true, error.kind()),
        Ok(Event::Notice(error)) => (false, error.kind()),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_error_is_a_loss_a_notice_or_a_counted_xrun() {
    let rig = play(ChannelMap::MONO, ramp(), 1, SampleFormat::F32, front());
    assert!(matches!(rig.output.try_recv(), Err(TryRecvError::Empty)));
    for lost in [
        ErrorKind::DeviceNotAvailable,
        ErrorKind::StreamInvalidated,
        ErrorKind::HostUnavailable,
    ] {
        rig.fake.error(Error::new(lost));
        assert_eq!(kind(rig.output.try_recv()), (true, lost));
    }
    for notice in [
        ErrorKind::DeviceChanged,
        ErrorKind::RealtimeDenied,
        ErrorKind::BackendError,
    ] {
        rig.fake.error(Error::new(notice));
        assert_eq!(kind(rig.output.try_recv()), (false, notice));
    }
    rig.fake.error(Error::new(ErrorKind::Xrun));
    rig.fake.error(Error::new(ErrorKind::Xrun));
    assert!(matches!(rig.output.try_recv(), Err(TryRecvError::Empty)));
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
        kind(rig.output.try_recv()),
        (true, ErrorKind::DeviceNotAvailable)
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
        kind(rig.output.try_recv()),
        (true, ErrorKind::DeviceNotAvailable)
    );
    assert_eq!(
        kind(rig.output.try_recv()),
        (false, ErrorKind::DeviceChanged)
    );
}
