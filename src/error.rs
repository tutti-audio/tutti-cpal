//! Why a stream did not open, or did not give back what it ran.

use cpal::SampleFormat;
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
/// use tutti_cpal::{Output, Routing, cpal};
/// use tutti_cpal::tutti_graph::Renderer;
///
/// fn open(device: &cpal::Device, config: cpal::StreamConfig, renderer: Renderer<f32>) {
///     let format = cpal::SampleFormat::F32;
///     match Output::open(device, config, format, Routing::new(), renderer) {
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
    /// cpal could not build the stream. The [source](std::error::Error::source) is cpal's error.
    #[error("cpal could not build the stream")]
    Stream(#[source] cpal::Error),
    /// The crate cannot read or write this sample format: 24-bit unsigned, 64-bit integers and DSD
    /// are not supported.
    #[error("sample format {0} is not supported")]
    Format(SampleFormat),
    /// The stream's sample rate differs from the graph's or the inlet's.
    ///
    /// To play at another rate, use [`Output::open_resampled`](crate::Output::open_resampled). From
    /// it, this means that one of the rates is not a whole number of hertz above zero, or that the
    /// graph's is more than 64 times the device's.
    #[error("the device rate {device} differs from the graph or inlet rate {}", .graph.get())]
    Rate {
        /// The rate in the stream's configuration, in hertz (frames per second).
        device: u32,
        /// The rate the graph or the inlet was made for.
        graph: SampleRate,
    },
    /// A device channel was named that the stream does not have.
    #[error("device channel {channel} does not exist; the stream has {width}")]
    Channel {
        /// The channel that was named, counted from 0.
        channel: u16,
        /// The number of channels the stream has.
        width: u16,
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
    /// The graph was built to render offline (not in step with a device), where its nodes may stop to
    /// wait or to allocate memory, which a sound callback must not.
    #[error("the renderer was prepared for offline rendering")]
    Offline,
}
