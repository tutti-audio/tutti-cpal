//! A sound card for tests, over cpal's `custom` host: an ordinary [`cpal::Device`] whose stream
//! the test drives. The test calls the data and error callbacks with the buffers, times and
//! errors it chooses, on the thread it chooses.
//!
//! A [`Fake`] is the device and its one stream. Its clones are the same device.

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{
    Data, DeviceDescription, DeviceDescriptionBuilder, DeviceId, Error, ErrorKind,
    InputCallbackInfo, InputStreamTimestamp, OutputCallbackInfo, OutputStreamTimestamp,
    SampleFormat, SizedSample, StreamConfig, StreamInstant, SupportedStreamConfig,
    SupportedStreamConfigRange,
};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

type OutputCallback = Box<dyn FnMut(&mut Data, &OutputCallbackInfo) + Send>;
type InputCallback = Box<dyn FnMut(&Data, &InputCallbackInfo) + Send>;
type ErrorCallback = Box<dyn FnMut(Error) + Send>;

#[derive(Default)]
struct State {
    output: Option<OutputCallback>,
    input: Option<InputCallback>,
    error: Option<ErrorCallback>,
    opened: Option<(StreamConfig, SampleFormat)>,
    playing: bool,
    refuse: Option<ErrorKind>,
    now: Duration,
    buffer_size: Option<u32>,
}

/// A sound card for tests. See the [crate docs](crate).
#[derive(Clone, Default)]
pub struct Fake(Arc<Mutex<State>>);

impl core::fmt::Debug for Fake {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Fake").finish_non_exhaustive()
    }
}

fn instant(since_origin: Duration) -> StreamInstant {
    StreamInstant::new(since_origin.as_secs(), since_origin.subsec_nanos())
}

impl Fake {
    /// A device with no stream.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The device, as cpal hands one to an app.
    #[must_use]
    pub fn device(&self) -> cpal::Device {
        cpal::Device::from(cpal::platform::CustomDevice::from_device(self.clone()))
    }

    /// Makes every stream built from now on fail with `kind`.
    pub fn refuse(&self, kind: ErrorKind) {
        self.state().refuse = Some(kind);
    }

    /// Sets what the stream's clock reads.
    pub fn set_now(&self, since_origin: Duration) {
        self.state().now = since_origin;
    }

    /// Sets the buffer size the stream states; it states none until then.
    pub fn set_buffer_size(&self, frames: u32) {
        self.state().buffer_size = Some(frames);
    }

    /// The configuration and format of the stream that is open.
    #[must_use]
    pub fn opened(&self) -> Option<(StreamConfig, SampleFormat)> {
        self.state().opened
    }

    /// Whether the stream is open and playing.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.state().playing
    }

    /// Calls the output callback with `buffer`, stamped as called at `callback` and played at
    /// `playback` on the stream's clock. Does nothing with no output stream open.
    pub fn output<T: SizedSample>(&self, buffer: &mut [T], callback: Duration, playback: Duration) {
        let info = OutputCallbackInfo::new(OutputStreamTimestamp {
            callback: instant(callback),
            playback: instant(playback),
        });
        let len = buffer.len();
        // SAFETY: the pointer and the length are those of `buffer`, whose values have the type
        // `T::FORMAT` names, and `data` lives no longer than the borrow of `buffer`.
        let mut data =
            unsafe { Data::from_parts(buffer.as_mut_ptr().cast::<()>(), len, T::FORMAT) };
        if let Some(call) = &mut self.state().output {
            call(&mut data, &info);
        }
    }

    /// Calls the input callback with `buffer`, stamped as called at `callback` and captured at
    /// `capture` on the stream's clock. Does nothing with no input stream open.
    pub fn input<T: SizedSample>(&self, buffer: &[T], callback: Duration, capture: Duration) {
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
        if let Some(call) = &mut self.state().input {
            call(&data, &info);
        }
    }

    /// Calls the error callback with `error`.
    pub fn error(&self, error: Error) {
        if let Some(call) = &mut self.state().error {
            call(error);
        }
    }
}

impl DeviceTrait for Fake {
    type SupportedInputConfigs = core::iter::Empty<SupportedStreamConfigRange>;
    type SupportedOutputConfigs = core::iter::Empty<SupportedStreamConfigRange>;
    type Stream = FakeStream;

    fn description(&self) -> Result<DeviceDescription, Error> {
        Ok(DeviceDescriptionBuilder::new("Fake").build())
    }

    fn id(&self) -> Result<DeviceId, Error> {
        Err(Error::new(ErrorKind::UnsupportedOperation))
    }

    fn supported_input_configs(&self) -> Result<Self::SupportedInputConfigs, Error> {
        Ok(core::iter::empty())
    }

    fn supported_output_configs(&self) -> Result<Self::SupportedOutputConfigs, Error> {
        Ok(core::iter::empty())
    }

    fn default_input_config(&self) -> Result<SupportedStreamConfig, Error> {
        Err(Error::new(ErrorKind::UnsupportedOperation))
    }

    fn default_output_config(&self) -> Result<SupportedStreamConfig, Error> {
        Err(Error::new(ErrorKind::UnsupportedOperation))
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
        if let Some(kind) = state.refuse {
            return Err(Error::new(kind));
        }
        state.input = Some(Box::new(data));
        state.error = Some(Box::new(error));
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
        if let Some(kind) = state.refuse {
            return Err(Error::new(kind));
        }
        state.output = Some(Box::new(data));
        state.error = Some(Box::new(error));
        state.opened = Some((config, format));
        Ok(FakeStream(self.clone()))
    }
}

/// The stream of a [`Fake`]. Dropping it drops the callbacks, as a backend does.
#[derive(Debug)]
pub struct FakeStream(Fake);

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
        instant(self.0.state().now)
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
        let callbacks = {
            let mut state = self.0.state();
            state.opened = None;
            state.playing = false;
            (state.output.take(), state.input.take(), state.error.take())
        };
        // Outside the lock: a callback's drop is the caller's code.
        drop(callbacks);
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
