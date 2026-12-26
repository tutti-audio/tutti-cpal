//! What a backend implements: a device, its configuration and its stream.

use crate::{DeviceError, InputCallback, OutputCallback, Reporter};
use core::fmt::Display;
use std::time::Duration;
use tutti_buffers::{ChannelCount, SampleFormat};
use tutti_graph::{Float, SampleRate, Samples};

/// The settings a stream is opened with.
///
/// [`OutputDevice::output_config`] and [`InputDevice::input_config`] return one that the device
/// takes.
///
/// # Examples
///
/// ```
/// use tutti_audio_device::StreamConfig;
/// use tutti_audio_device::tutti_buffers::{ChannelCount, SampleFormat};
/// use tutti_audio_device::tutti_graph::{SampleRate, Samples};
///
/// let config = StreamConfig {
///     channels: ChannelCount::STEREO,
///     sample_rate: SampleRate::HZ_48000,
///     format: SampleFormat::F32,
///     buffer_size: Some(Samples::new(512)),
/// };
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreamConfig {
    /// The channels of the device, such as two for headphones.
    pub channels: ChannelCount,
    /// How many frames the device plays or records per second.
    pub sample_rate: SampleRate,
    /// How the device stores a value.
    pub format: SampleFormat,
    /// How many frames the device asks for at once, or `None` for its own choice.
    ///
    /// It is a wish: a device that refuses the size is opened with its own.
    /// [`Status::max_callback`](crate::Status::max_callback) says what it asks for.
    pub buffer_size: Option<Samples>,
}

/// A device that can play sound, such as speakers or headphones.
///
/// A backend implements it, and [`Output::open`](crate::Output::open) takes it. The device's
/// [`Display`] is its name, to show to a user.
///
/// There is no `dyn OutputDevice`, because the stream is compiled for the graph's sample type. An
/// app that chooses between several backends while it runs can put them in an enum.
///
/// # Examples
///
/// A device without hardware, which throws the sound away. It asks for 10 ms at a time, on a thread
/// of its own:
///
/// ```
/// use std::sync::Arc;
/// use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
/// use std::thread::{self, JoinHandle};
/// use std::time::{Duration, Instant};
/// use std::fmt;
/// use tutti_audio_device::tutti_buffers::{ChannelCount, SampleFormat};
/// use tutti_audio_device::tutti_graph::{Float, Graph, SampleRate};
/// use tutti_audio_device::{
///     DeviceError, Output, OutputCallback, OutputDevice, OutputTime, Reporter, Routing, Stream,
///     StreamConfig,
/// };
///
/// struct Nowhere;
///
/// impl fmt::Display for Nowhere {
///     fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
///         f.write_str("Nowhere")
///     }
/// }
///
/// impl OutputDevice for Nowhere {
///     fn output_config(&self, _: Option<SampleRate>) -> Result<StreamConfig, DeviceError> {
///         Ok(StreamConfig {
///             channels: ChannelCount::STEREO,
///             sample_rate: SampleRate::HZ_48000,
///             format: SampleFormat::F32,
///             buffer_size: None,
///         })
///     }
///
///     fn open_output<F: Float>(
///         &self,
///         config: StreamConfig,
///         mut callback: OutputCallback<F>,
///         _: Reporter,
///     ) -> Result<Box<dyn Stream>, DeviceError> {
///         let start = Instant::now();
///         let plays = Arc::new(AtomicBool::new(false));
///         let ends = Arc::new(AtomicBool::new(false));
///         let (is_playing, is_over) = (Arc::clone(&plays), Arc::clone(&ends));
///         let thread = thread::spawn(move || {
///             let mut buffer = vec![0.0_f32; 480 * config.channels.count()];
///             while !is_over.load(Relaxed) {
///                 if is_playing.load(Relaxed) {
///                     let now = start.elapsed();
///                     let time = OutputTime { called: now, heard: now };
///                     callback.render(&mut buffer, time, |value: f32| value);
///                 }
///                 thread::sleep(Duration::from_millis(10));
///             }
///         });
///         Ok(Box::new(NowhereStream { start, plays, ends, thread: Some(thread) }))
///     }
/// }
///
/// struct NowhereStream {
///     start: Instant,
///     plays: Arc<AtomicBool>,
///     ends: Arc<AtomicBool>,
///     thread: Option<JoinHandle<()>>,
/// }
///
/// impl Stream for NowhereStream {
///     fn play(&self) -> Result<(), DeviceError> {
///         self.plays.store(true, Relaxed);
///         Ok(())
///     }
///
///     fn pause(&self) -> Result<(), DeviceError> {
///         self.plays.store(false, Relaxed);
///         Ok(())
///     }
///
///     fn now(&self) -> Duration {
///         self.start.elapsed()
///     }
/// }
///
/// impl Drop for NowhereStream {
///     fn drop(&mut self) {
///         self.ends.store(true, Relaxed);
///         self.thread.take().map(JoinHandle::join);
///     }
/// }
///
/// fn main() -> Result<(), Box<dyn std::error::Error>> {
///     let config = Nowhere.output_config(None)?;
///     let parts = Graph::<f32>::builder().sample_rate(config.sample_rate).build()?;
///     let output = Output::open(&Nowhere, config, Routing::new(), parts.renderer)?;
///     output.play()?;
///     while output.status().frames < 960 {
///         thread::sleep(Duration::from_millis(1));
///     }
///     output.stop()?;
///     Ok(())
/// }
/// ```
pub trait OutputDevice: Display {
    /// Returns settings that the device accepts, at `sample_rate` if it can play at that rate.
    ///
    /// With `None`, or a rate it does not have, they are the ones the device prefers.
    ///
    /// # Errors
    ///
    /// Returns an error if the device is gone, or has no format that this crate can write.
    fn output_config(&self, sample_rate: Option<SampleRate>) -> Result<StreamConfig, DeviceError>;

    /// Creates a stream, not yet playing, that calls `callback` for each buffer it needs.
    ///
    /// Apps call [`Output::open`](crate::Output::open) instead.
    ///
    /// Each buffer has to have the channels and the sample rate of `config`. The backend gives what
    /// goes wrong later to `reporter`. It drops both when the stream is dropped, as soon as it can:
    /// the app waits for the graph to come back.
    ///
    /// # Errors
    ///
    /// Returns an error if the device does not open with `config`.
    fn open_output<F: Float>(
        &self,
        config: StreamConfig,
        callback: OutputCallback<F>,
        reporter: Reporter,
    ) -> Result<Box<dyn Stream>, DeviceError>;
}

/// A device that can record sound, such as a microphone.
///
/// A backend implements it, and [`Input::open`](crate::Input::open) takes it. The device's
/// [`Display`] is its name, to show to a user.
pub trait InputDevice: Display {
    /// Returns settings that the device accepts, at `sample_rate` if it can record at that rate.
    ///
    /// With `None`, or a rate it does not have, they are the ones the device prefers.
    ///
    /// # Errors
    ///
    /// Returns an error if the device is gone, or has no format that this crate can read.
    fn input_config(&self, sample_rate: Option<SampleRate>) -> Result<StreamConfig, DeviceError>;

    /// Creates a stream, not yet recording, that calls `callback` with each buffer it records.
    ///
    /// Apps call [`Input::open`](crate::Input::open) instead. The rest is as for
    /// [`OutputDevice::open_output`].
    ///
    /// # Errors
    ///
    /// Returns an error if the device does not open with `config`.
    fn open_input<F: Float>(
        &self,
        config: StreamConfig,
        callback: InputCallback<F>,
        reporter: Reporter,
    ) -> Result<Box<dyn Stream>, DeviceError>;
}

/// An open stream of a device, which stops when it is dropped.
///
/// A backend implements it. Apps use it through [`Output`](crate::Output) and
/// [`Input`](crate::Input).
///
/// It is [`Send`], so that the app can keep its `Output` on any thread. A backend whose handles
/// have to stay on one thread, as those of JavaScript do, keeps them there and sends messages to
/// them.
pub trait Stream: Send {
    /// Starts or resumes calling the callback.
    ///
    /// # Errors
    ///
    /// Returns an error if the device cannot start.
    fn play(&self) -> Result<(), DeviceError>;

    /// Pauses calling the callback.
    ///
    /// # Errors
    ///
    /// Returns an error if the device cannot pause.
    fn pause(&self) -> Result<(), DeviceError>;

    /// Returns the time of the stream's clock, which the times given to the callback are of.
    fn now(&self) -> Duration;

    /// Returns how many frames the device asks for at once, if it is known before it has.
    fn buffer_size(&self) -> Option<Samples> {
        None
    }
}
