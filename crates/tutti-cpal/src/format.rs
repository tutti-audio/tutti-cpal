//! The device formats this crate reads and writes, each as the `tutti_buffers` format its
//! values convert through.

use cpal::Sample as _;
use tutti_buffers::{Sample, SampleFormat};

/// A value of a device's buffer.
pub(crate) trait DeviceSample: cpal::SizedSample + Send + 'static {
    /// The format with the same values.
    type Tutti: Sample;

    fn from_tutti(value: Self::Tutti) -> Self;

    fn to_tutti(self) -> Self::Tutti;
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

/// Returns the format with the same values as cpal's `format`, or `None` for one with none: the
/// 24-bit unsigned, the 64-bit integers and DSD.
pub(crate) const fn from_cpal(format: cpal::SampleFormat) -> Option<SampleFormat> {
    Some(match format {
        cpal::SampleFormat::I8 => SampleFormat::I8,
        cpal::SampleFormat::I16 => SampleFormat::I16,
        cpal::SampleFormat::I24 => SampleFormat::I24,
        cpal::SampleFormat::I32 => SampleFormat::I32,
        cpal::SampleFormat::U8 => SampleFormat::U8,
        cpal::SampleFormat::U16 => SampleFormat::U16,
        cpal::SampleFormat::U32 => SampleFormat::U32,
        cpal::SampleFormat::F32 => SampleFormat::F32,
        cpal::SampleFormat::F64 => SampleFormat::F64,
        _ => return None,
    })
}

/// Calls `what` with cpal's type of `format`, or returns `None` if it has none.
pub(crate) fn with_format<W: WithSample>(format: SampleFormat, what: W) -> Option<W::Output> {
    Some(match format {
        SampleFormat::I8 => what.with::<i8>(),
        SampleFormat::I16 => what.with::<i16>(),
        SampleFormat::I24 => what.with::<cpal::I24>(),
        SampleFormat::I32 => what.with::<i32>(),
        SampleFormat::U8 => what.with::<u8>(),
        SampleFormat::U16 => what.with::<u16>(),
        SampleFormat::U32 => what.with::<u32>(),
        SampleFormat::F32 => what.with::<f32>(),
        SampleFormat::F64 => what.with::<f64>(),
        _ => return None,
    })
}
