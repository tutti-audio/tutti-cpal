//! Which configuration a device is opened with.

use crate::fake::Fake;
use crate::rig::{config, graph, ramp, speaker};
use tutti_cpal::cpal::{
    BufferSize, Error, ErrorKind, SampleFormat as CpalFormat, SupportedBufferSize,
    SupportedStreamConfig, SupportedStreamConfigRange,
};
use tutti_cpal::tutti_audio_device::tutti_buffers::{ChannelCount, SampleFormat};
use tutti_cpal::tutti_audio_device::tutti_graph::{ChannelMap, RenderMode, SampleRate, Samples};
use tutti_cpal::tutti_audio_device::tutti_nodes_inlet::Inlet;
use tutti_cpal::tutti_audio_device::{
    DeviceErrorKind, Event, Input, InputDevice, OpenErrorKind, Output, OutputDevice, Routing,
    StreamConfig,
};

const SIZES: SupportedBufferSize = SupportedBufferSize::Range { min: 64, max: 1024 };

fn default(channels: u16, rate: u32, format: CpalFormat) -> SupportedStreamConfig {
    SupportedStreamConfig::new(channels, rate, SIZES, format)
}

fn range(channels: u16, min: u32, max: u32, format: CpalFormat) -> SupportedStreamConfigRange {
    SupportedStreamConfigRange::new(channels, min, max, SIZES, format)
}

/// What a device states for `sample_rate`: the channels, the rate and the format.
fn chosen(fake: &Fake, sample_rate: Option<SampleRate>) -> (usize, f64, SampleFormat) {
    let output = fake.device().output_config(sample_rate).unwrap();
    // The two directions choose alike.
    assert_eq!(fake.device().input_config(sample_rate), Ok(output));
    assert_eq!(output.buffer_size, None);
    let StreamConfig {
        channels,
        sample_rate,
        format,
        ..
    } = output;
    (channels.count(), sample_rate.get(), format)
}

#[test]
fn a_device_prefers_its_default() {
    let fake = Fake::new();
    let supported = vec![range(6, 44_100, 96_000, CpalFormat::F32)];
    fake.support(default(2, 44_100, CpalFormat::I16), supported);
    assert_eq!(chosen(&fake, None), (2, 44_100.0, SampleFormat::I16));
}

#[test]
fn a_device_plays_at_the_wanted_rate_with_the_channels_and_format_of_its_default() {
    let fake = Fake::new();
    let supported = vec![
        range(2, 44_100, 48_000, CpalFormat::I16),
        range(2, 44_100, 48_000, CpalFormat::F32),
        range(6, 44_100, 48_000, CpalFormat::I16),
    ];
    fake.support(default(2, 44_100, CpalFormat::I16), supported);
    assert_eq!(
        chosen(&fake, Some(SampleRate::HZ_48000)),
        (2, 48_000.0, SampleFormat::I16)
    );
}

#[test]
fn a_device_without_the_wanted_rate_prefers_its_default() {
    let fake = Fake::new();
    let supported = vec![range(2, 44_100, 44_100, CpalFormat::F32)];
    fake.support(default(2, 44_100, CpalFormat::F32), supported);
    // The second is not a whole number, and must not count as the 44100 it is cut to.
    for wanted in [48_000.0, 44_100.5] {
        let wanted = SampleRate::new(wanted).unwrap();
        assert_eq!(
            chosen(&fake, Some(wanted)),
            (2, 44_100.0, SampleFormat::F32)
        );
    }
}

#[test]
fn a_format_without_a_conversion_is_not_chosen() {
    for format in [
        CpalFormat::U24,
        CpalFormat::I64,
        CpalFormat::U64,
        CpalFormat::DsdU8,
    ] {
        let fake = Fake::new();
        let other = range(2, 48_000, 48_000, format);
        fake.support(default(2, 48_000, format), vec![other]);
        let error = fake.device().output_config(None).unwrap_err();
        assert_eq!(error.kind(), DeviceErrorKind::UnsupportedConfig);
        assert!(error.to_string().contains(&format.to_string()), "{error}");

        let supported = vec![other, range(2, 48_000, 48_000, CpalFormat::I32)];
        fake.support(default(2, 48_000, format), supported);
        assert_eq!(chosen(&fake, None), (2, 48_000.0, SampleFormat::I32));
    }
}

#[test]
fn a_device_that_is_gone_has_no_configuration() {
    let error = Fake::new().device().output_config(None).unwrap_err();
    assert_eq!(error.kind(), DeviceErrorKind::NotAvailable);
}

/// Opens an output that wants `frames` at once.
fn open(fake: &Fake, frames: usize) -> Output<f32> {
    let (renderer, _graph) = graph(ChannelMap::MONO, ramp(), RenderMode::Realtime);
    let config = StreamConfig {
        buffer_size: Some(Samples::new(frames)),
        ..config(2)
    };
    let routing = Routing::straight(speaker(), ChannelCount::MONO);
    Output::open(&fake.device(), config, routing, renderer).unwrap()
}

#[test]
fn a_device_gets_the_closest_buffer_size_it_has() {
    let fake = Fake::new();
    let supported = vec![range(2, 48_000, 48_000, CpalFormat::F32)];
    fake.support(default(2, 48_000, CpalFormat::F32), supported);
    for (wanted, size) in [(1, 64), (512, 512), (4_096, 1_024)] {
        let output = open(&fake, wanted);
        let (opened, _) = fake.opened().unwrap();
        assert_eq!(opened.buffer_size, BufferSize::Fixed(size));
        drop(output);
    }
}

#[test]
fn a_device_that_refuses_a_buffer_size_opens_with_its_own() {
    let fake = Fake::new();
    fake.refuse_fixed_buffer();
    let output = open(&fake, 128);
    let asked: Vec<_> = fake.asked().iter().map(|c| c.buffer_size).collect();
    assert_eq!(asked, [BufferSize::Fixed(128), BufferSize::Default]);
    // The callback of the second try is the one that plays.
    let mut buffer = [9.0_f32; 4];
    fake.output(&mut buffer, Default::default(), Default::default());
    assert_eq!(buffer, [0.0, 0.0, 1.0 / 1_048_576.0, 0.0]);
    assert!(!output.is_closed());
}

/// The app asks for a rate, and must not lose a channel for it.
#[test]
fn a_rate_with_fewer_channels_is_not_chosen() {
    let fake = Fake::new();
    let mono = range(1, 44_100, 44_100, CpalFormat::F32);
    let stereo = range(2, 48_000, 48_000, CpalFormat::F32);
    let six = range(6, 44_100, 44_100, CpalFormat::F32);
    let wanted = SampleRate::new(44_100.0);
    fake.support(default(2, 48_000, CpalFormat::F32), vec![mono, stereo]);
    assert_eq!(chosen(&fake, wanted), (2, 48_000.0, SampleFormat::F32));
    fake.support(default(2, 48_000, CpalFormat::F32), vec![mono, stereo, six]);
    assert_eq!(chosen(&fake, wanted), (6, 44_100.0, SampleFormat::F32));
}

#[test]
fn a_configuration_of_cpal_can_be_opened() {
    let config = tutti_cpal::stream_config(&default(8, 96_000, CpalFormat::I32)).unwrap();
    assert_eq!(config.channels.count(), 8);
    assert_eq!(config.sample_rate.get(), 96_000.0);
    assert_eq!(config.format, SampleFormat::I32);
    let unknown = tutti_cpal::stream_config(&default(2, 48_000, CpalFormat::DsdU8));
    assert_eq!(
        unknown.unwrap_err().kind(),
        DeviceErrorKind::UnsupportedConfig
    );
}

#[test]
fn an_input_gets_the_closest_buffer_size_or_its_own() {
    let fake = Fake::new();
    let supported = vec![range(2, 48_000, 48_000, CpalFormat::F32)];
    fake.support(default(2, 48_000, CpalFormat::F32), supported);
    fake.refuse_fixed_buffer();
    let (_inlet, writer) =
        Inlet::<f32>::new(ChannelMap::MONO, Samples::new(64), SampleRate::HZ_48000);
    let config = StreamConfig {
        buffer_size: Some(Samples::new(8)),
        ..config(2)
    };
    let input = Input::<f32>::open(&fake.device(), config, &[0], writer).unwrap();
    let asked: Vec<_> = fake.asked().iter().map(|c| c.buffer_size).collect();
    assert_eq!(asked, [BufferSize::Fixed(64), BufferSize::Default]);
    assert!(!input.is_closed());
}

#[test]
fn a_device_that_refuses_twice_gives_its_reason() {
    let fake = Fake::new();
    fake.refuse(ErrorKind::PermissionDenied);
    let (renderer, _graph) = graph(ChannelMap::MONO, ramp(), RenderMode::Realtime);
    let config = StreamConfig {
        buffer_size: Some(Samples::new(64)),
        ..config(2)
    };
    let routing = Routing::straight(speaker(), ChannelCount::MONO);
    let refused = Output::open(&fake.device(), config, routing, renderer).unwrap_err();
    let OpenErrorKind::Device(error) = refused.kind() else {
        panic!("{refused:?}");
    };
    assert_eq!(error.kind(), DeviceErrorKind::PermissionDenied);
    assert_eq!(fake.asked().len(), 2);
}

#[test]
fn an_error_says_what_cpal_says() {
    let fake = Fake::new();
    let output = open(&fake, 64);
    let reported = |error| {
        fake.error(error);
        match output.next_event() {
            Some(Event::Lost(error) | Event::Notice(error)) => error,
            other => panic!("{other:?}"),
        }
    };
    let error = reported(Error::with_message(ErrorKind::BackendError, "code 7"));
    assert_eq!(error.kind(), DeviceErrorKind::Other);
    assert_eq!(error.message(), Some("code 7"));
    let error = reported(Error::new(ErrorKind::ResourceExhausted));
    assert!(error.to_string().contains("memory"), "{error}");
}

#[test]
fn a_device_that_is_gone_can_still_be_printed() {
    let fake = Fake::new();
    assert_eq!(fake.device().to_string(), "Fake");
    fake.forget_name();
    assert_eq!(fake.device().to_string(), "unknown device");
}
