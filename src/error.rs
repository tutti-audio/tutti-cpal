//! Why a stream did not open, or did not give back what it ran.

use cpal::SampleFormat;
use tutti_graph::SampleRate;

/// A stream that did not open, with the value that was passed in to run it.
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

    /// What was wrong.
    #[must_use]
    pub fn kind(&self) -> &OpenErrorKind {
        &self.kind
    }

    /// The value that was passed in, to open another stream with.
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

/// Why [`stop`](crate::Output::stop) did not give back what was passed to `open`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum StopError {
    /// The callback panicked. What it ran may be half changed, and is dropped by `stop`.
    #[error("the callback panicked")]
    Panicked,
    /// The backend did not drop the callback in the time `stop` waits, so what it ran is still
    /// with the backend.
    #[error("the backend did not drop the stream's callback")]
    NotReturned,
}

/// What was wrong with an open.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum OpenErrorKind {
    /// cpal refused the stream.
    #[error("cpal could not build the stream")]
    Stream(#[source] cpal::Error),
    /// The format has no conversion here: the 24-bit unsigned, the 64-bit integers and DSD.
    #[error("sample format {0} is not supported")]
    Format(SampleFormat),
    /// The stream's rate is not the graph's, or the inlet's. Nothing resamples.
    #[error("the device rate {device} differs from the graph or inlet rate {}", .graph.get())]
    Rate {
        /// The rate of the stream's configuration, in hertz.
        device: u32,
        /// The rate the graph was prepared for, or the inlet states.
        graph: SampleRate,
    },
    /// A device channel that the stream does not have was named.
    #[error("device channel {channel} does not exist; the stream has {width}")]
    Channel {
        /// The channel named, from 0.
        channel: u16,
        /// The channels of the stream.
        width: u16,
    },
    /// Two connections play on one device channel.
    #[error("device channel {0} is routed twice; sum in the graph")]
    Twice(u16),
    /// Not one device channel was chosen for each channel of the inlet.
    #[error("{given} channels chosen for an inlet of {inlet}")]
    Width {
        /// The device channels chosen.
        given: usize,
        /// The channels of the inlet.
        inlet: usize,
    },
    /// The renderer was prepared for offline rendering, where a node may block and allocate.
    #[error("the renderer was prepared for offline rendering")]
    Offline,
}
