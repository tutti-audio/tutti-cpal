//! The device formats this crate reads and writes, each as the `tutti_buffers` format its
//! values convert through.

use cpal::{Sample as _, SampleFormat};
use tutti_buffers::Sample;

/// A value of a device's buffer.
pub(crate) trait DeviceSample: cpal::SizedSample + Send + 'static {
    /// The format with the same values.
    type Tutti: Sample;

    fn from_tutti(value: Self::Tutti) -> Self;

    fn to_tutti(self) -> Self::Tutti;

    /// The format's silence.
    fn silence() -> Self {
        Self::from_tutti(<Self::Tutti as Sample>::SILENCE)
    }
}

macro_rules! same_type {
    ($($t:ty),*) => {$(
        impl DeviceSample for $t {
            type Tutti = $t;

            fn from_tutti(value: $t) -> Self {
                value
            }

            fn to_tutti(self) -> $t {
                self
            }
        }
    )*};
}

same_type!(i8, i16, i32, u8, u16, u32, f32, f64);

// cpal's 24 bits are in an `i32`, tutti's in three bytes.
impl DeviceSample for cpal::I24 {
    type Tutti = tutti_buffers::I24;

    fn from_tutti(value: tutti_buffers::I24) -> Self {
        // Both ranges are -2^23..2^23.
        cpal::I24::new(value.get()).unwrap_or(cpal::I24::EQUILIBRIUM)
    }

    fn to_tutti(self) -> tutti_buffers::I24 {
        // Both ranges are -2^23..2^23.
        tutti_buffers::I24::new(self.inner()).unwrap_or(tutti_buffers::I24::ZERO)
    }
}

/// Something done with the Rust type of a device format.
pub(crate) trait WithSample {
    type Output;

    fn with<D: DeviceSample>(self) -> Self::Output;
}

/// Returns whether this crate can read and write samples of `format`.
///
/// It cannot for 24-bit unsigned and 64-bit integers, and for DSD. A stream of such a format is
/// refused with [`OpenErrorKind::Format`](crate::OpenErrorKind::Format).
///
/// # Examples
///
/// Choosing among what a device offers:
///
/// ```
/// use tutti_cpal::cpal::{SampleFormat, SupportedStreamConfigRange};
///
/// fn best(configs: Vec<SupportedStreamConfigRange>) -> Option<SupportedStreamConfigRange> {
///     let configs = configs.into_iter();
///     configs
///         .filter(|config| tutti_cpal::is_supported(config.sample_format()))
///         .max_by(SupportedStreamConfigRange::cmp_default_heuristics)
/// }
///
/// assert!(tutti_cpal::is_supported(SampleFormat::I16));
/// assert!(!tutti_cpal::is_supported(SampleFormat::DsdU8));
/// ```
#[must_use]
pub fn is_supported(format: SampleFormat) -> bool {
    struct Any;

    impl WithSample for Any {
        type Output = ();

        fn with<D: DeviceSample>(self) {}
    }

    with_format(format, Any).is_ok()
}

/// Calls `what` with the type of `format`, or returns it for a format with none here: the
/// 24-bit unsigned, the 64-bit integers and DSD.
pub(crate) fn with_format<W: WithSample>(format: SampleFormat, what: W) -> Result<W::Output, W> {
    Ok(match format {
        SampleFormat::I8 => what.with::<i8>(),
        SampleFormat::I16 => what.with::<i16>(),
        SampleFormat::I24 => what.with::<cpal::I24>(),
        SampleFormat::I32 => what.with::<i32>(),
        SampleFormat::U8 => what.with::<u8>(),
        SampleFormat::U16 => what.with::<u16>(),
        SampleFormat::U32 => what.with::<u32>(),
        SampleFormat::F32 => what.with::<f32>(),
        SampleFormat::F64 => what.with::<f64>(),
        _ => return Err(what),
    })
}
