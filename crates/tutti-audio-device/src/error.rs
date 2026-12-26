//! Why a stream did not open, or did not give back what it ran.

use std::borrow::Cow;
use tutti_buffers::ChannelCount;
use tutti_graph::SampleRate;

/// The error of a stream that did not open, carrying back the value you passed in.
///
/// [`Output::open`](crate::Output::open) takes a renderer and
/// [`Input::open`](crate::Input::open) takes a writer. Neither can be made again from nothing, so
/// a failed call returns it inside this error, where `T` is its type. It prints as its
/// [`kind`](Self::kind).
///
/// # Examples
///
/// ```no_run
/// use tutti_audio_device::tutti_graph::Renderer;
/// use tutti_audio_device::{Output, OutputDevice, Routing, StreamConfig};
///
/// fn open(device: &impl OutputDevice, config: StreamConfig, renderer: Renderer<f32>) {
///     match Output::open(device, config, Routing::new(), renderer) {
///         Ok(output) => println!("{output:?}"),
///         Err(refused) => {
///             println!("{}", refused.kind());
///             // The renderer, ready for another try.
///             let renderer = refused.into_inner();
///         }
///     }
/// }
/// ```
pub struct OpenError<T> {
    kind: OpenErrorKind,
    /// Boxed, so that the error is small beside a `Result`'s success.
    value: Box<T>,
}

impl<T> OpenError<T> {
    pub(crate) fn new(kind: OpenErrorKind, value: T) -> Self {
        Self {
            kind,
            value: Box::new(value),
        }
    }

    /// Returns why the stream did not open.
    #[must_use]
    pub fn kind(&self) -> &OpenErrorKind {
        &self.kind
    }

    /// Returns the value that was passed to `open`, to open another stream with.
    ///
    /// See the [type's example](Self#examples).
    #[must_use]
    pub fn into_inner(self) -> T {
        *self.value
    }
}

impl<T> core::fmt::Debug for OpenError<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OpenError")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl<T> core::fmt::Display for OpenError<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Display::fmt(&self.kind, f)
    }
}

impl<T> std::error::Error for OpenError<T> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        std::error::Error::source(&self.kind)
    }
}

/// Why `stop` could not return what was passed to `open`.
///
/// This is the error of [`Output::stop`](crate::Output::stop) and
/// [`Input::stop`](crate::Input::stop). Either way the stream is stopped, and the renderer or
/// writer is not coming back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum StopError {
    /// The callback panicked. The renderer or writer may be half changed, and `stop` drops it.
    #[error("the callback panicked")]
    Panicked,
    /// The backend did not drop the stream's callback in the time `stop` waits, so the renderer or
    /// writer is still with the backend.
    #[error("the backend did not drop the stream's callback")]
    NotReturned,
}

/// The reason a stream did not open.
///
/// It comes from [`OpenError::kind`].
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum OpenErrorKind {
    /// The device did not open. The [source](std::error::Error::source) says why.
    #[error("the device did not open")]
    Device(#[source] DeviceError),
    /// The stream's sample rate differs from the graph's or the inlet's.
    ///
    /// To play at another rate, use [`Output::open_resampled`](crate::Output::open_resampled). From
    /// it, this means that one of the rates is not a whole number of hertz, or that the
    /// graph's is more than 64 times the device's.
    #[error("the device rate {} differs from the graph or inlet rate {}", .device.get(), .graph.get())]
    Rate {
        /// The rate in the stream's configuration.
        device: SampleRate,
        /// The rate the graph or the inlet was made for.
        graph: SampleRate,
    },
    /// A device channel was named that the stream does not have.
    #[error("device channel {channel} does not exist; the stream has {}", .channels.count())]
    Channel {
        /// The channel that was named, counted from 0.
        channel: u16,
        /// The number of channels the stream has.
        channels: ChannelCount,
    },
    /// The [`Routing`](crate::Routing) puts two things on this device channel. Add them together in
    /// the graph instead.
    #[error("device channel {0} is routed twice; sum in the graph")]
    Twice(u16),
    /// The number of device channels chosen for an input differs from the inlet's channel count.
    #[error("{given} channels chosen for an inlet of {inlet}")]
    Width {
        /// The number of device channels chosen.
        given: usize,
        /// The number of channels the inlet has.
        inlet: usize,
    },
    /// The graph was built to render offline (not in step with a device), where its nodes may stop
    /// to wait or to allocate memory, which a sound callback must not.
    #[error("the renderer was prepared for offline rendering")]
    Offline,
}

/// Why a device failed, as its backend tells it.
///
/// [`kind`](Self::kind) is for the program to decide by, and the text is for the user to read.
///
/// # Examples
///
/// ```
/// use tutti_audio_device::{DeviceError, DeviceErrorKind};
///
/// let error = DeviceError::new(DeviceErrorKind::Busy).with_message("used by another program");
/// assert_eq!(error.kind(), DeviceErrorKind::Busy);
/// assert_eq!(error.to_string(), "the device is busy: used by another program");
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceError {
    kind: DeviceErrorKind,
    message: Option<Cow<'static, str>>,
}

impl DeviceError {
    /// Creates an error of `kind`, without a message.
    #[must_use]
    pub const fn new(kind: DeviceErrorKind) -> Self {
        Self {
            kind,
            message: None,
        }
    }

    /// Adds what the system said about it.
    #[must_use]
    pub fn with_message(mut self, message: impl Into<Cow<'static, str>>) -> Self {
        self.message = Some(message.into());
        self
    }

    /// Returns what kind of error it is.
    #[must_use]
    pub const fn kind(&self) -> DeviceErrorKind {
        self.kind
    }

    /// Returns what the system said about it, if it did.
    #[must_use]
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }
}

impl core::fmt::Display for DeviceError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Display::fmt(&self.kind, f)?;
        match &self.message {
            Some(message) => write!(f, ": {message}"),
            None => Ok(()),
        }
    }
}

impl std::error::Error for DeviceError {}

/// The kinds of [`DeviceError`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum DeviceErrorKind {
    /// The device is gone, for example unplugged, or was never there.
    #[error("the device is not available")]
    NotAvailable,
    /// The audio system that the device belongs to is not running.
    #[error("the audio system is not available")]
    SystemNotAvailable,
    /// The stream's settings no longer hold, and it has to be opened again.
    #[error("the stream is no longer valid")]
    Invalidated,
    /// Another program or stream uses the device. A later try can work.
    #[error("the device is busy")]
    Busy,
    /// The user or the system does not let this program use the device.
    #[error("the system does not allow access to the device")]
    PermissionDenied,
    /// The device does not have these settings.
    #[error("the device does not support this configuration")]
    UnsupportedConfig,
    /// The device or its backend cannot do this, such as pause.
    #[error("the device does not support this operation")]
    UnsupportedOperation,
    /// The sound moved to another device, and plays on.
    #[error("the sound moved to another device")]
    Moved,
    /// The audio thread got no priority. The sound plays on, and glitches are more likely.
    #[error("the audio thread was refused real-time priority")]
    RealtimeDenied,
    /// Anything else.
    #[error("the device failed")]
    Other,
}

impl DeviceErrorKind {
    /// Returns `true` if a stream that reports it is over, so that another one has to be opened.
    #[must_use]
    pub const fn is_loss(self) -> bool {
        matches!(
            self,
            Self::NotAvailable | Self::SystemNotAvailable | Self::Invalidated
        )
    }
}
