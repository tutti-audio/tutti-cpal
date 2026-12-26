//! A device feeding an inlet.

use crate::fake::Fake;
use crate::rig::{config, speaker};
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Waker};
use std::time::Duration;
use tutti_cpal::cpal::{Error, ErrorKind, I24, SizedSample};
use tutti_cpal::tutti_audio_device::tutti_buffers::SampleFormat;
use tutti_cpal::tutti_audio_device::tutti_graph::{
    ChannelMap, Frame, Graph, NodeKey, Port, Renderer, SampleRate, Samples, Wire,
};
use tutti_cpal::tutti_audio_device::tutti_nodes_inlet::{Inlet, InletWriter};
use tutti_cpal::tutti_audio_device::web_time::Instant;
use tutti_cpal::tutti_audio_device::{DeviceErrorKind, Event, Input, OpenErrorKind, StreamConfig};

/// A graph that plays an inlet, and the inlet's writer.
struct Mic {
    renderer: Renderer<f32>,
    // Dropped after `renderer`, which holds the inlet's node.
    _graph: Graph<f32>,
}

fn inlet(map: ChannelMap, capacity: usize) -> (Mic, InletWriter<f32>) {
    let parts = Graph::<f32>::builder()
        .sample_rate(SampleRate::HZ_48000)
        .workers(0)
        .build()
        .unwrap();
    let mut graph = parts.graph;
    let (node, writer) = Inlet::<f32>::new(map, Samples::new(capacity), SampleRate::HZ_48000);
    let source = NodeKey::new(1);
    let declaration = graph
        .add(source, node)
        .map_err(|error| error.to_string())
        .unwrap();
    let [out] = declaration.audio_outputs().indices().unwrap();
    let sink = graph.add_output(speaker(), map).unwrap();
    graph
        .connect(Wire::audio(Port::new(source, out), sink))
        .unwrap();
    graph.commit().unwrap();
    let mic = Mic {
        renderer: parts.renderer,
        _graph: graph,
    };
    (mic, writer)
}

impl Mic {
    /// The graph's next `frames` frames, one `Vec` for each channel.
    fn render(&mut self, frames: usize) -> Vec<Vec<f32>> {
        let mut channels: Vec<Vec<f32>> = Vec::new();
        self.renderer
            .render(Samples::new(frames), |offset, _, planes| {
                for channel in 0.. {
                    let Some(plane) = planes.get_plane(channel) else {
                        break;
                    };
                    if channels.len() <= channel {
                        channels.push(vec![f32::NAN; frames]);
                    }
                    channels[channel][offset.get()..][..plane.len()].copy_from_slice(plane);
                }
            });
        channels
    }
}

fn open(
    fake: &Fake,
    channels: u16,
    format: SampleFormat,
    taken: &[u16],
    writer: InletWriter<f32>,
) -> Input<f32> {
    let config = StreamConfig {
        format,
        ..config(channels)
    };
    let input = Input::open(&fake.device(), config, taken, writer).unwrap();
    input.play().unwrap();
    input
}

fn capture<T: SizedSample>(fake: &Fake, buffer: &[T]) {
    fake.input(buffer, Duration::ZERO, Duration::ZERO);
}

/// Sample `n` of a capture: a value of its own, exact in an `f32`.
fn value(n: usize) -> f32 {
    n as f32 / 65_536.0
}

#[test]
fn each_inlet_channel_takes_its_device_channel() {
    let (mut mic, writer) = inlet(ChannelMap::STEREO, 4096);
    let fake = Fake::new();
    let _input = open(&fake, 3, SampleFormat::F32, &[2, 0], writer);
    // More frames than are converted at once, in two callbacks.
    let buffer: Vec<f32> = (0..1000 * 3).map(value).collect();
    capture(&fake, &buffer[..999 * 3]);
    capture(&fake, &buffer[999 * 3..]);
    let planes = mic.render(1000);
    let taken = |channel: usize| {
        (0..1000)
            .map(|f| value(f * 3 + channel))
            .collect::<Vec<_>>()
    };
    assert_eq!(planes, [taken(2), taken(0)]);
}

#[test]
fn every_format_arrives_as_the_graphs_float() {
    fn check<T: SizedSample>(format: SampleFormat, device: [T; 3], graph: [f32; 3]) {
        let (mut mic, writer) = inlet(ChannelMap::MONO, 64);
        let fake = Fake::new();
        let _input = open(&fake, 1, format, &[0], writer);
        capture(&fake, &device);
        assert_eq!(mic.render(3), [graph.to_vec()], "{format:?}");
    }
    let exact = [0.0, 0.5, -1.0];
    check(SampleFormat::I8, [0_i8, 64, -128], exact);
    check(SampleFormat::I16, [0_i16, 16_384, -32_768], exact);
    check(
        SampleFormat::I24,
        [0, 4_194_304, -8_388_608].map(|v| I24::new(v).unwrap()),
        exact,
    );
    check(SampleFormat::I32, [0_i32, 1 << 30, i32::MIN], exact);
    check(SampleFormat::U8, [128_u8, 192, 0], exact);
    check(SampleFormat::U16, [32_768_u16, 49_152, 0], exact);
    check(SampleFormat::U32, [1_u32 << 31, 3 << 30, 0], exact);
    check(SampleFormat::F32, exact, exact);
    check(SampleFormat::F64, [0.0_f64, 0.5, -1.0], exact);
}

#[test]
fn frames_the_ring_has_no_room_for_are_the_newest_and_are_counted() {
    let (mut mic, writer) = inlet(ChannelMap::MONO, 500);
    let fake = Fake::new();
    let input = open(&fake, 1, SampleFormat::F32, &[0], writer);
    let buffer: Vec<f32> = (0..600).map(value).collect();
    capture(&fake, &buffer);
    assert_eq!(input.status().dropped, 100);
    capture(&fake, &buffer[..10]);
    assert_eq!(input.status().dropped, 110);
    assert_eq!(mic.render(500), [buffer[..500].to_vec()]);
    // There is room again.
    capture(&fake, &buffer[..10]);
    assert_eq!(input.status().dropped, 110);
    assert_eq!(mic.render(10), [buffer[..10].to_vec()]);
}

#[test]
fn an_input_status_counts_and_states_when_a_frame_was_captured() {
    let (_mic, writer) = inlet(ChannelMap::MONO, 4096);
    let fake = Fake::new();
    let input = open(&fake, 2, SampleFormat::F32, &[0], writer);
    let status = input.status();
    assert_eq!((status.callbacks, status.latency), (0, None));
    assert!(status.captured_at(Frame::new(0)).is_none());

    let ms = Duration::from_millis;
    // Frame 0 was captured at 970 ms on the stream's clock, which reads 1,000 ms.
    fake.input(&[0.0_f32; 960], ms(1000), ms(970));
    fake.input(&[0.0_f32; 960], ms(1010), ms(980));
    fake.set_now(ms(1000));
    let before = Instant::now();
    let status = input.status();
    let after = Instant::now();
    assert_eq!((status.callbacks, status.frames), (2, 960));
    assert_eq!(status.latency, Some(ms(30)));
    // The newest callback's first frame, 480.
    let captured = status.captured_at(Frame::new(480)).unwrap();
    assert!(before - ms(20) <= captured && captured <= after - ms(20));
    assert_eq!(status.captured_at(Frame::new(0)), Some(captured - ms(10)));

    // And back: the frame captured at an instant.
    assert_eq!(status.frame_at(captured), Some(Frame::new(480)));
    assert_eq!(status.frame_at(captured - ms(10)), Some(Frame::new(0)));
    assert_eq!(status.frame_at(captured - ms(11)), None);

    // A capture time after the callback's is no time.
    fake.input(&[0.0_f32; 2], ms(2000), ms(2001));
    assert_eq!(input.status().latency, None);
    assert!(input.status().captured_at(Frame::new(0)).is_some());
}

#[test]
fn each_refusal_gives_the_writer_back() {
    let (mut mic, writer) = inlet(ChannelMap::MONO, 64);
    let fake = Fake::new();
    let refused = |writer, sample_rate, channels: &[u16]| {
        let config = StreamConfig {
            sample_rate,
            ..config(2)
        };
        let error = Input::open(&fake.device(), config, channels, writer).unwrap_err();
        let kind = format!("{:?}", error.kind());
        (kind, error.into_inner())
    };
    let rate = SampleRate::HZ_48000;
    let (kind, writer) = refused(writer, SampleRate::HZ_44100, &[0]);
    assert!(kind.starts_with("Rate"), "{kind}");
    let (kind, writer) = refused(writer, rate, &[0, 1]);
    assert_eq!(kind, "Width { given: 2, inlet: 1 }");
    let (kind, writer) = refused(writer, rate, &[2]);
    assert!(kind.starts_with("Channel { channel: 2,"), "{kind}");
    fake.refuse(ErrorKind::DeviceBusy);
    let error = Input::open(&fake.device(), config(2), &[0], writer).unwrap_err();
    assert!(matches!(
        error.kind(),
        OpenErrorKind::Device(error) if error.kind() == DeviceErrorKind::Busy
    ));

    let fake = Fake::new();
    let _input = open(&fake, 1, SampleFormat::F32, &[0], error.into_inner());
    capture(&fake, &[0.25_f32]);
    assert_eq!(mic.render(1), [vec![0.25]]);
}

/// Stops `input`, the callbacks `fake` was told to keep dropped on another thread once the
/// stream is gone.
fn stop(input: Input<f32>, fake: &Fake) -> InletWriter<f32> {
    let handle = fake.clone();
    let backend = std::thread::spawn(move || {
        while handle.opened().is_some() {
            std::thread::yield_now();
        }
        handle.drop_callbacks();
    });
    let writer = input.stop().unwrap();
    backend.join().unwrap();
    writer
}

#[test]
fn the_writer_that_comes_back_feeds_the_same_inlet() {
    let (mut mic, writer) = inlet(ChannelMap::MONO, 64);
    let fake = Fake::new();
    let input = open(&fake, 1, SampleFormat::F32, &[0], writer);
    fake.keep_callbacks();
    capture(&fake, &[0.25_f32]);
    let writer = stop(input, &fake);

    let fake = Fake::new();
    let _input = open(&fake, 1, SampleFormat::F32, &[0], writer);
    capture(&fake, &[0.5_f32]);
    assert_eq!(mic.render(2), [vec![0.25, 0.5]]);
}

#[test]
fn a_capture_callback_does_not_allocate_or_free_even_once_its_inlet_is_gone() {
    let (mic, writer) = inlet(ChannelMap::STEREO, 100);
    let fake = Fake::new();
    let input = open(&fake, 2, SampleFormat::I16, &[0, 1], writer);
    let buffer = vec![0_i16; 2000];
    assert_no_alloc::assert_no_alloc(|| capture(&fake, &buffer));
    drop(mic);
    assert_no_alloc::assert_no_alloc(|| capture(&fake, &buffer));
    fake.error(Error::new(ErrorKind::DeviceNotAvailable));
    assert!(matches!(input.next_event(), Some(Event::Lost(_))));
    fake.error(Error::new(ErrorKind::Xrun));
    assert_eq!(input.status().xruns, 1);
}

#[test]
fn a_device_frame_has_the_number_the_inlet_counts_past_a_drop() {
    let (mut mic, writer) = inlet(ChannelMap::MONO, 500);
    let fake = Fake::new();
    let input = open(&fake, 1, SampleFormat::F32, &[0], writer);
    let buffer: Vec<f32> = (0..600).map(value).collect();
    capture(&fake, &buffer[..400]);
    assert_eq!(input.status().accepted_frame(Frame::new(399)), Some(399));
    assert_eq!(input.status().accepted_frame(Frame::new(400)), None);
    // 100 of these fit, and 100 are dropped.
    capture(&fake, &buffer[400..]);
    for frame in [0, 399, 450, 599] {
        assert_eq!(input.status().accepted_frame(Frame::new(frame)), None);
    }
    assert_eq!(mic.render(500), [buffer[..500].to_vec()]);
    capture(&fake, &buffer[..10]);
    let status = input.status();
    // Device frame 600 is the 501st the writer accepted.
    assert_eq!(status.accepted_frame(Frame::new(600)), Some(500));
    assert_eq!(status.accepted_frame(Frame::new(609)), Some(509));
    assert_eq!(status.accepted_frame(Frame::new(610)), None);
}

#[test]
fn a_device_frame_counts_on_from_an_earlier_stream_of_the_writer() {
    let (mut mic, writer) = inlet(ChannelMap::MONO, 100);
    let fake = Fake::new();
    let input = open(&fake, 1, SampleFormat::F32, &[0], writer);
    fake.keep_callbacks();
    // 100 of these fit, and 20 are dropped.
    capture(&fake, &[0.25_f32; 120]);
    let writer = stop(input, &fake);

    assert_eq!(writer.accepted(), 100);
    mic.render(100);
    let fake = Fake::new();
    let input = open(&fake, 1, SampleFormat::F32, &[0], writer);
    capture(&fake, &[0.5_f32; 10]);
    let status = input.status();
    assert_eq!(status.accepted_frame(Frame::new(0)), Some(100));
    assert_eq!(status.accepted_frame(Frame::new(9)), Some(109));
    assert_eq!(status.accepted_frame(Frame::new(10)), None);
}

#[test]
fn an_input_notifies_of_a_report_and_of_its_close() {
    let (notifiers, _tick) = tutti_rt_notify::Notifiers::new();
    let (notifier, mut listener) = notifiers.notifier();
    let mut notified = || {
        let mut cx = Context::from_waker(Waker::noop());
        pin!(listener.notified()).poll(&mut cx).is_ready()
    };
    let (_mic, writer) = inlet(ChannelMap::MONO, 64);
    let fake = Fake::new();
    let input = open(&fake, 1, SampleFormat::F32, &[0], writer).with_notify(notifier);
    assert!(notified());
    fake.error(Error::new(ErrorKind::DeviceNotAvailable));
    assert!(notified() && !input.is_closed());
    fake.drop_callbacks();
    assert!(notified() && input.is_closed());
    assert!(matches!(input.next_event(), Some(Event::Lost(_))));
}
