//! A device of cpal as one that `tutti-audio-device` plays on and records from.

use crate::error::device_error;
use crate::format::{self, DeviceSample, WithSample, with_format};
use core::fmt;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SupportedBufferSize, SupportedStreamConfig, SupportedStreamConfigRange};
use std::time::Duration;
use tutti_audio_device::{
    DeviceError, DeviceErrorKind, InputCallback, InputDevice, InputTime, OutputCallback,
    OutputDevice, OutputTime, Reporter, StreamConfig,
};
use tutti_buffers::ChannelCount;
use tutti_graph::{Float, SampleRate, Samples};

/// A sound card, or another device that the system plays on or records from.
///
/// Give it to [`Output::open`](tutti_audio_device::Output::open) or
/// [`Input::open`](tutti_audio_device::Input::open). For a device that the user chose from a list,
/// make one from a [`cpal::Device`] with [`new`](Self::new).
///
/// # Examples
///
/// ```no_run
/// use tutti_cpal::Device;
/// use tutti_cpal::tutti_audio_device::OutputDevice;
///
/// fn main() -> Result<(), Box<dyn std::error::Error>> {
///     let speakers = Device::default_output().ok_or("no output device")?;
///     let config = speakers.output_config(None)?;
///     println!("{speakers} plays {} frames per second", config.sample_rate.get());
///     Ok(())
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Device(cpal::Device);

impl Device {
    /// Creates a device from one of cpal's.
    ///
    /// # Examples
    ///
    /// Listing the outputs, to let the user choose:
    ///
    /// ```no_run
    /// use tutti_cpal::cpal::traits::HostTrait;
    /// use tutti_cpal::{Device, cpal};
    ///
    /// fn outputs() -> Result<Vec<Device>, cpal::Error> {
    ///     let devices = cpal::default_host().output_devices()?;
    ///     Ok(devices.map(Device::new).collect())
    /// }
    /// ```
    #[must_use]
    pub const fn new(device: cpal::Device) -> Self {
        Self(device)
    }

    /// Returns the device that the system plays on by default, or `None` if there is none.
    ///
    /// Some systems move the sound along when the user chooses another default. On the others it
    /// stays on this device.
    #[must_use]
    pub fn default_output() -> Option<Self> {
        cpal::default_host().default_output_device().map(Self)
    }

    /// Returns the device that the system records from by default, or `None` if there is none.
    #[must_use]
    pub fn default_input() -> Option<Self> {
        cpal::default_host().default_input_device().map(Self)
    }

    /// Returns cpal's device.
    #[must_use]
    pub const fn as_cpal(&self) -> &cpal::Device {
        &self.0
    }
}

impl From<cpal::Device> for Device {
    fn from(device: cpal::Device) -> Self {
        Self(device)
    }
}

impl fmt::Display for Device {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // cpal's own `Display` returns an error for a device that is gone, and `to_string` panics on one.
        match self.0.description() {
            Ok(description) => description.fmt(f),
            Err(_) => f.write_str("unknown device"),
        }
    }
}

impl OutputDevice for Device {
    fn output_config(&self, sample_rate: Option<SampleRate>) -> Result<StreamConfig, DeviceError> {
        let default = self.0.default_output_config().map_err(device_error)?;
        choose(default, sample_rate, || {
            let configs = self.0.supported_output_configs().map_err(device_error)?;
            Ok(configs.collect())
        })
    }

    fn open_output<F: Float>(
        &self,
        config: StreamConfig,
        callback: OutputCallback<F>,
        reporter: Reporter,
    ) -> Result<Box<dyn tutti_audio_device::Stream>, DeviceError> {
        let configs = || self.0.supported_output_configs().map(Iterator::collect);
        let build = BuildOutput {
            device: &self.0,
            config: to_cpal(&config, configs)?,
            callback,
            reporter,
        };
        open(config, build)
    }
}

impl InputDevice for Device {
    fn input_config(&self, sample_rate: Option<SampleRate>) -> Result<StreamConfig, DeviceError> {
        let default = self.0.default_input_config().map_err(device_error)?;
        choose(default, sample_rate, || {
            let configs = self.0.supported_input_configs().map_err(device_error)?;
            Ok(configs.collect())
        })
    }

    fn open_input<F: Float>(
        &self,
        config: StreamConfig,
        callback: InputCallback<F>,
        reporter: Reporter,
    ) -> Result<Box<dyn tutti_audio_device::Stream>, DeviceError> {
        let configs = || self.0.supported_input_configs().map(Iterator::collect);
        let build = BuildInput {
            device: &self.0,
            config: to_cpal(&config, configs)?,
            callback,
            reporter,
        };
        open(config, build)
    }
}

/// Returns the configuration closest to `default`, at `sample_rate` if there is one.
fn choose(
    default: SupportedStreamConfig,
    sample_rate: Option<SampleRate>,
    configs: impl FnOnce() -> Result<Vec<SupportedStreamConfigRange>, DeviceError>,
) -> Result<StreamConfig, DeviceError> {
    let is_wanted = |hertz: u32| sample_rate.is_none_or(|rate| f64::from(hertz) == rate.get());
    let is_supported = |format| format::from_cpal(format).is_some();
    if is_wanted(default.sample_rate()) && is_supported(default.sample_format()) {
        return stream_config(&default);
    }
    let is_default = |range: &SupportedStreamConfigRange| {
        let channels = range.channels() == default.channels();
        (channels, range.sample_format() == default.sample_format())
    };
    let mut configs = configs()?;
    configs.retain(|range| is_supported(range.sample_format()));
    // The best is the last one.
    configs.sort_by(|a, b| {
        let order = is_default(a).cmp(&is_default(b));
        order.then_with(|| a.cmp_default_heuristics(b))
    });
    // A rate that is not a whole number is none of a device, and becomes another one here.
    let whole = sample_rate.map(|rate| rate.get() as u32);
    let whole = whole.filter(|&hertz| is_wanted(hertz));
    let at_rate = whole.and_then(|hertz| {
        // Converting the rate loses less than leaving out a channel.
        let has_all =
            |range: &&_| SupportedStreamConfigRange::channels(range) >= default.channels();
        let mut best_first = configs.iter().rev().filter(has_all);
        best_first.find_map(|range| range.try_with_sample_rate(hertz))
    });
    if let Some(chosen) = at_rate {
        return stream_config(&chosen);
    }
    if is_supported(default.sample_format()) {
        return stream_config(&default);
    }
    let best = configs.last().ok_or_else(|| {
        let format = default.sample_format();
        DeviceError::new(DeviceErrorKind::UnsupportedConfig)
            .with_message(format!("the sample format {format} is not supported"))
    })?;
    let standard = best.try_with_standard_sample_rate();
    stream_config(&standard.unwrap_or_else(|| best.with_max_sample_rate()))
}

/// Returns the settings that stand for one of cpal's configurations, with a buffer size of the
/// device's choice.
///
/// Use it where [`OutputDevice::output_config`] does not choose what you need, such as all channels
/// of an audio interface.
///
/// # Errors
///
/// Returns an error if its sample format is one that cannot be converted, such as DSD.
///
/// # Examples
///
/// The settings with the most channels:
///
/// ```no_run
/// use tutti_cpal::cpal::traits::DeviceTrait;
/// use tutti_cpal::tutti_audio_device::StreamConfig;
/// use tutti_cpal::{Device, stream_config};
///
/// fn widest(device: &Device) -> Result<Option<StreamConfig>, Box<dyn std::error::Error>> {
///     let configs = device.as_cpal().supported_output_configs()?;
///     let configs = configs.map(|range| range.with_max_sample_rate());
///     let configs = configs.filter_map(|config| stream_config(&config).ok());
///     Ok(configs.max_by_key(|config| config.channels))
/// }
/// ```
pub fn stream_config(supported: &SupportedStreamConfig) -> Result<StreamConfig, DeviceError> {
    let unsupported = || DeviceError::new(DeviceErrorKind::UnsupportedConfig);
    Ok(StreamConfig {
        channels: ChannelCount::from_count(supported.channels()),
        sample_rate: SampleRate::new(f64::from(supported.sample_rate())).ok_or_else(unsupported)?,
        format: format::from_cpal(supported.sample_format()).ok_or_else(unsupported)?,
        buffer_size: None,
    })
}

/// Returns `config` for cpal, with the closest buffer size among `configs`.
fn to_cpal(
    config: &StreamConfig,
    configs: impl FnOnce() -> Result<Vec<SupportedStreamConfigRange>, cpal::Error>,
) -> Result<cpal::StreamConfig, DeviceError> {
    let unsupported = || DeviceError::new(DeviceErrorKind::UnsupportedConfig);
    let channels = u16::from(config.channels);
    let hertz = config.sample_rate.get();
    // A rate that is not a whole number, or is too large, is not equal to what it becomes.
    let sample_rate = hertz as u32;
    if f64::from(sample_rate) != hertz {
        return Err(unsupported());
    }
    let buffer_size = match config.buffer_size {
        None => cpal::BufferSize::Default,
        Some(frames) => {
            let frames = u32::try_from(frames.get()).unwrap_or(u32::MAX).max(1);
            // One that lists nothing gets the size as it is, and may still take it.
            let configs = configs().unwrap_or_default();
            let range = configs.iter().find(|range| {
                range.channels() == channels
                    && format::from_cpal(range.sample_format()) == Some(config.format)
                    && (range.min_sample_rate()..=range.max_sample_rate()).contains(&sample_rate)
            });
            cpal::BufferSize::Fixed(match range.map(SupportedStreamConfigRange::buffer_size) {
                Some(&SupportedBufferSize::Range { min, max }) => frames.max(min).min(max),
                _ => frames,
            })
        }
    };
    Ok(cpal::StreamConfig {
        channels,
        sample_rate,
        buffer_size,
    })
}

/// Opens the stream that `build` makes for the format of `config`.
fn open<B>(
    config: StreamConfig,
    build: B,
) -> Result<Box<dyn tutti_audio_device::Stream>, DeviceError>
where
    B: WithSample<Output = Result<cpal::Stream, cpal::Error>>,
{
    let stream = with_format(config.format, build)
        .ok_or_else(|| DeviceError::new(DeviceErrorKind::UnsupportedConfig))?;
    Ok(Box::new(Stream(stream.map_err(device_error)?)))
}

/// An open stream of cpal.
struct Stream(cpal::Stream);

impl tutti_audio_device::Stream for Stream {
    fn play(&self) -> Result<(), DeviceError> {
        self.0.play().map_err(device_error)
    }

    fn pause(&self) -> Result<(), DeviceError> {
        self.0.pause().map_err(device_error)
    }

    fn now(&self) -> Duration {
        since_start(self.0.now())
    }

    fn buffer_size(&self) -> Option<Samples> {
        let frames = self.0.buffer_size().ok()?;
        Some(Samples::new(frames as usize))
    }
}

/// Returns a time of a stream's clock as the time since the clock's start.
fn since_start(instant: cpal::StreamInstant) -> Duration {
    Duration::from_nanos(u64::try_from(instant.as_nanos()).unwrap_or(u64::MAX))
}

/// Gives what cpal reports to `reporter`.
fn report(reporter: Reporter) -> impl FnMut(cpal::Error) + Send + 'static {
    move |error| match error.kind() {
        cpal::ErrorKind::Xrun => reporter.xrun(),
        _ => reporter.error(device_error(error)),
    }
}

/// Builds an output stream with the callback for one device format.
struct BuildOutput<'a, F: Float> {
    device: &'a cpal::Device,
    config: cpal::StreamConfig,
    callback: OutputCallback<F>,
    reporter: Reporter,
}

impl<F: Float> WithSample for BuildOutput<'_, F> {
    type Output = Result<cpal::Stream, cpal::Error>;

    fn with<D: DeviceSample>(self) -> Self::Output {
        let mut callback = self.callback;
        self.device.build_output_stream::<D, _, _>(
            self.config,
            move |data: &mut [D], info: &cpal::OutputCallbackInfo| {
                let at = info.timestamp();
                let time = OutputTime {
                    called: since_start(at.callback),
                    heard: since_start(at.playback),
                };
                callback.render(data, time, D::from_tutti);
            },
            report(self.reporter),
            None,
        )
    }
}

/// Builds an input stream with the callback for one device format.
struct BuildInput<'a, F: Float> {
    device: &'a cpal::Device,
    config: cpal::StreamConfig,
    callback: InputCallback<F>,
    reporter: Reporter,
}

impl<F: Float> WithSample for BuildInput<'_, F> {
    type Output = Result<cpal::Stream, cpal::Error>;

    fn with<D: DeviceSample>(self) -> Self::Output {
        let mut callback = self.callback;
        self.device.build_input_stream::<D, _, _>(
            self.config,
            move |data: &[D], info: &cpal::InputCallbackInfo| {
                let at = info.timestamp();
                let time = InputTime {
                    called: since_start(at.callback),
                    recorded: since_start(at.capture),
                };
                callback.capture(data, time, D::to_tutti);
            },
            report(self.reporter),
            None,
        )
    }
}
