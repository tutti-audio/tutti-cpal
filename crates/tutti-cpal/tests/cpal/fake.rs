//! A sound card for tests, over cpal's `custom` host: an ordinary [`cpal::Device`] whose stream
//! the test drives. The test calls the data and error callbacks with the buffers, times and
//! errors it chooses, on the thread it chooses.
//!
//! A [`Fake`] is the device and its one stream. Its clones are the same device.

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{
    BufferSize, Data, DeviceDescription, DeviceDescriptionBuilder, DeviceId, Error, ErrorKind,
    InputCallbackInfo, InputStreamTimestamp, OutputCallbackInfo, OutputStreamTimestamp,
    SampleFormat, SizedSample, StreamConfig, StreamInstant, SupportedStreamConfig,
    SupportedStreamConfigRange,
};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tutti_cpal::Device;

type OutputCallback = Box<dyn FnMut(&mut Data, &OutputCallbackInfo) + Send>;
type InputCallback = Box<dyn FnMut(&Data, &InputCallbackInfo) + Send>;
type ErrorCallback = Box<dyn FnMut(Error) + Send>;

/// The callbacks are apart from the rest and from each other, so that the error callback can be
/// called from inside a data callback, as a backend does.
#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    output: Mutex<Option<OutputCallback>>,
    input: Mutex<Option<InputCallback>>,
    error: Mutex<Option<ErrorCallback>>,
}

#[derive(Default)]
struct State {
    keep_callbacks: bool,
    opened: Option<(StreamConfig, SampleFormat)>,
    playing: bool,
    refuse: Option<ErrorKind>,
    has_no_name: bool,
    refuse_fixed: bool,
    /// The configurations it was asked to open with.
    asked: Vec<StreamConfig>,
    default: Option<SupportedStreamConfig>,
    supported: Vec<SupportedStreamConfigRange>,
    now: Duration,
    /// Where the clock's time passes from, while it is running.
    since: Option<Instant>,
    buffer_size: Option<u32>,
}

/// A sound card for tests. See the [module docs](self).
#[derive(Clone, Default)]
pub(crate) struct Fake(Arc<Shared>);

impl core::fmt::Debug for Fake {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Fake").finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn instant(since_origin: Duration) -> StreamInstant {
    StreamInstant::new(since_origin.as_secs(), since_origin.subsec_nanos())
}

impl Fake {
    /// A device with no stream.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.0.state)
    }

    /// The device, as an app makes one from cpal's.
    #[must_use]
    pub(crate) fn device(&self) -> Device {
        Device::new(cpal::platform::CustomDevice::from_device(self.clone()).into())
    }

    /// Makes every stream built from now on fail with `kind`.
    pub(crate) fn refuse(&self, kind: ErrorKind) {
        self.state().refuse = Some(kind);
    }

    /// Has no description from now on, as a device that is gone.
    pub(crate) fn forget_name(&self) {
        self.state().has_no_name = true;
    }

    /// Refuses every buffer size but its own.
    pub(crate) fn refuse_fixed_buffer(&self) {
        self.state().refuse_fixed = true;
    }

    /// The configurations it was asked to open with, the refused ones too.
    pub(crate) fn asked(&self) -> Vec<StreamConfig> {
        self.state().asked.clone()
    }

    /// Sets the configurations that the device states; it states none until then.
    pub(crate) fn support(
        &self,
        default: SupportedStreamConfig,
        supported: Vec<SupportedStreamConfigRange>,
    ) {
        let mut state = self.state();
        state.default = Some(default);
        state.supported = supported;
    }

    fn default_config(&self) -> Result<SupportedStreamConfig, Error> {
        let default = self.state().default;
        default.ok_or_else(|| Error::new(ErrorKind::DeviceNotAvailable))
    }

    /// Sets what the stream's clock reads, and leaves it there.
    pub(crate) fn set_now(&self, since_origin: Duration) {
        let mut state = self.state();
        state.now = since_origin;
        state.since = None;
    }

    /// Makes the stream's clock go on from `since_origin` as time passes from `start`, as a
    /// device's does. Two fakes given one `start` keep one time between them.
    pub(crate) fn run_clock(&self, start: Instant, since_origin: Duration) {
        let mut state = self.state();
        state.now = since_origin;
        state.since = Some(start);
    }

    /// Sets the buffer size the stream states; it states none until then.
    pub(crate) fn set_buffer_size(&self, frames: u32) {
        self.state().buffer_size = Some(frames);
    }

    /// The configuration and format of the stream that is open.
    #[must_use]
    pub(crate) fn opened(&self) -> Option<(StreamConfig, SampleFormat)> {
        self.state().opened
    }

    /// Whether the stream is open and playing.
    #[must_use]
    pub(crate) fn is_playing(&self) -> bool {
        self.state().playing
    }

    /// Calls the output callback with `buffer`, stamped as called at `callback` and played at
    /// `playback` on the stream's clock. Does nothing with no output stream open.
    pub(crate) fn output<T: SizedSample>(
        &self,
        buffer: &mut [T],
        callback: Duration,
        playback: Duration,
    ) {
        let info = OutputCallbackInfo::new(OutputStreamTimestamp {
            callback: instant(callback),
            playback: instant(playback),
        });
        let len = buffer.len();
        // SAFETY: the pointer and the length are those of `buffer`, whose values have the type
        // `T::FORMAT` names, and `data` lives no longer than the borrow of `buffer`.
        let mut data =
            unsafe { Data::from_parts(buffer.as_mut_ptr().cast::<()>(), len, T::FORMAT) };
        if let Some(call) = &mut *lock(&self.0.output) {
            call(&mut data, &info);
        }
    }

    /// Calls the input callback with `buffer`, stamped as called at `callback` and captured at
    /// `capture` on the stream's clock. Does nothing with no input stream open.
    pub(crate) fn input<T: SizedSample>(
        &self,
        buffer: &[T],
        callback: Duration,
        capture: Duration,
    ) {
        let info = InputCallbackInfo::new(InputStreamTimestamp {
            callback: instant(callback),
            capture: instant(capture),
        });
        // SAFETY: the pointer and the length are those of `buffer`, whose values have the type
        // `T::FORMAT` names; an input callback takes `&Data`, so nothing is written through the
        // pointer, and `data` lives no longer than the borrow of `buffer`.
        let data = unsafe {
            Data::from_parts(
                buffer.as_ptr().cast_mut().cast::<()>(),
                buffer.len(),
                T::FORMAT,
            )
        };
        if let Some(call) = &mut *lock(&self.0.input) {
            call(&data, &info);
        }
    }

    /// Calls the error callback with `error`. It may be called from inside a data callback.
    pub(crate) fn error(&self, error: Error) {
        if let Some(call) = &mut *lock(&self.0.error) {
            call(error);
        }
    }

    /// Makes a drop of the stream leave its callbacks in place, for
    /// [`drop_callbacks`](Self::drop_callbacks), as a backend does that drops them on a thread
    /// of its own.
    pub(crate) fn keep_callbacks(&self) {
        self.state().keep_callbacks = true;
    }

    /// Drops the callbacks, on this thread.
    pub(crate) fn drop_callbacks(&self) {
        let output = lock(&self.0.output).take();
        let input = lock(&self.0.input).take();
        let error = lock(&self.0.error).take();
        // Outside the locks: a callback's drop is the caller's code.
        drop((output, input, error));
    }
}

impl DeviceTrait for Fake {
    type SupportedInputConfigs = std::vec::IntoIter<SupportedStreamConfigRange>;
    type SupportedOutputConfigs = std::vec::IntoIter<SupportedStreamConfigRange>;
    type Stream = FakeStream;

    fn description(&self) -> Result<DeviceDescription, Error> {
        if self.state().has_no_name {
            return Err(Error::new(ErrorKind::DeviceNotAvailable));
        }
        Ok(DeviceDescriptionBuilder::new("Fake").build())
    }

    fn id(&self) -> Result<DeviceId, Error> {
        Err(Error::new(ErrorKind::UnsupportedOperation))
    }

    fn supported_input_configs(&self) -> Result<Self::SupportedInputConfigs, Error> {
        Ok(self.state().supported.clone().into_iter())
    }

    fn supported_output_configs(&self) -> Result<Self::SupportedOutputConfigs, Error> {
        Ok(self.state().supported.clone().into_iter())
    }

    fn default_input_config(&self) -> Result<SupportedStreamConfig, Error> {
        self.default_config()
    }

    fn default_output_config(&self) -> Result<SupportedStreamConfig, Error> {
        self.default_config()
    }

    fn build_input_stream_raw<D, E>(
        &self,
        config: StreamConfig,
        format: SampleFormat,
        data: D,
        error: E,
        _: Option<Duration>,
    ) -> Result<FakeStream, Error>
    where
        D: FnMut(&Data, &InputCallbackInfo) + Send + 'static,
        E: FnMut(Error) + Send + 'static,
    {
        let mut state = self.state();
        state.asked.push(config);
        if let Some(kind) = state.refuse {
            return Err(Error::new(kind));
        }
        if state.refuse_fixed && config.buffer_size != BufferSize::Default {
            return Err(Error::new(ErrorKind::UnsupportedConfig));
        }
        *lock(&self.0.input) = Some(Box::new(data));
        *lock(&self.0.error) = Some(Box::new(error));
        state.opened = Some((config, format));
        Ok(FakeStream(self.clone()))
    }

    fn build_output_stream_raw<D, E>(
        &self,
        config: StreamConfig,
        format: SampleFormat,
        data: D,
        error: E,
        _: Option<Duration>,
    ) -> Result<FakeStream, Error>
    where
        D: FnMut(&mut Data, &OutputCallbackInfo) + Send + 'static,
        E: FnMut(Error) + Send + 'static,
    {
        let mut state = self.state();
        state.asked.push(config);
        if let Some(kind) = state.refuse {
            return Err(Error::new(kind));
        }
        if state.refuse_fixed && config.buffer_size != BufferSize::Default {
            return Err(Error::new(ErrorKind::UnsupportedConfig));
        }
        *lock(&self.0.output) = Some(Box::new(data));
        *lock(&self.0.error) = Some(Box::new(error));
        state.opened = Some((config, format));
        Ok(FakeStream(self.clone()))
    }
}

/// The stream of a [`Fake`]. Dropping it drops the callbacks, as a backend does, unless
/// [`keep_callbacks`](Fake::keep_callbacks) was called.
#[derive(Debug)]
pub(crate) struct FakeStream(Fake);

impl StreamTrait for FakeStream {
    fn play(&self) -> Result<(), Error> {
        self.0.state().playing = true;
        Ok(())
    }

    fn pause(&self) -> Result<(), Error> {
        self.0.state().playing = false;
        Ok(())
    }

    fn now(&self) -> StreamInstant {
        let state = self.0.state();
        let passed = state.since.map_or(Duration::ZERO, |start| start.elapsed());
        instant(state.now + passed)
    }

    fn buffer_size(&self) -> Result<cpal::FrameCount, Error> {
        self.0
            .state()
            .buffer_size
            .ok_or_else(|| Error::new(ErrorKind::UnsupportedOperation))
    }
}

impl Drop for FakeStream {
    fn drop(&mut self) {
        let keep = {
            let mut state = self.0.state();
            state.opened = None;
            state.playing = false;
            state.keep_callbacks
        };
        if !keep {
            self.0.drop_callbacks();
        }
    }
}

// `Fake` is a `DeviceTrait`, which asks for these.
impl PartialEq for Fake {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Fake {}

impl core::hash::Hash for Fake {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

impl core::fmt::Display for Fake {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Fake")
    }
}
