//! Each device format gets the values the conversion rule of `tutti_buffers::Sample` states:
//! scaled by 2^(n-1), rounded half to even, clipped, offset binary for the unsigned ones.

use crate::rig::{Signal, play, speaker};
use std::sync::Arc;
use tutti_cpal::cpal::{I24, Sample as _, SizedSample};
use tutti_cpal::tutti_audio_device::Routing;
use tutti_cpal::tutti_audio_device::tutti_buffers::SampleFormat;
use tutti_cpal::tutti_audio_device::tutti_graph::ChannelMap;

/// Silence, halves, full scale, past full scale, and two values half way between 16-bit steps.
const VALUES: [f32; 9] = [
    0.0,
    0.5,
    -0.5,
    1.0,
    -1.0,
    2.0,
    -2.0,
    1.5 / 32768.0,
    2.5 / 32768.0,
];

/// What a mono device of `format` gets for [`VALUES`], into a buffer that starts full of `fill`.
fn played<T: SizedSample>(format: SampleFormat, fill: T) -> Vec<T> {
    let signal: Signal = Arc::new(|frame, _| VALUES[frame as usize % VALUES.len()]);
    let routing = Routing::new().connect(speaker(), 0, 0);
    let rig = play(ChannelMap::MONO, signal, 1, format, routing);
    let mut buffer = vec![fill; VALUES.len()];
    rig.call(&mut buffer);
    buffer
}

#[test]
fn a_signed_integer_device_gets_the_scaled_values() {
    assert_eq!(
        played::<i8>(SampleFormat::I8, 0),
        [0, 64, -64, 127, -128, 127, -128, 0, 0]
    );
    assert_eq!(
        played::<i16>(SampleFormat::I16, 0),
        [0, 16384, -16384, 32767, -32768, 32767, -32768, 2, 2]
    );
    assert_eq!(
        played::<i32>(SampleFormat::I32, 0),
        [
            0,
            1 << 30,
            -(1 << 30),
            i32::MAX,
            i32::MIN,
            i32::MAX,
            i32::MIN,
            3 << 15,
            5 << 15
        ]
    );
}

#[test]
fn a_24_bit_device_gets_the_scaled_values() {
    let expected = [
        0,
        1 << 22,
        -(1 << 22),
        (1 << 23) - 1,
        -(1 << 23),
        (1 << 23) - 1,
        -(1 << 23),
        384,
        640,
    ];
    let got: Vec<i32> = played(SampleFormat::I24, I24::EQUILIBRIUM)
        .into_iter()
        .map(I24::inner)
        .collect();
    assert_eq!(got, expected);
}

#[test]
fn an_unsigned_device_gets_offset_binary() {
    assert_eq!(
        played::<u8>(SampleFormat::U8, 0),
        [128, 192, 64, 255, 0, 255, 0, 128, 128]
    );
    assert_eq!(
        played::<u16>(SampleFormat::U16, 0),
        [32768, 49152, 16384, 65535, 0, 65535, 0, 32770, 32770]
    );
    let mid = 1_u32 << 31;
    assert_eq!(
        played::<u32>(SampleFormat::U32, 0),
        [
            mid,
            mid + (1 << 30),
            mid - (1 << 30),
            u32::MAX,
            0,
            u32::MAX,
            0,
            mid + (3 << 15),
            mid + (5 << 15)
        ]
    );
}

#[test]
fn a_float_device_gets_the_values_as_they_are() {
    assert_eq!(played::<f32>(SampleFormat::F32, 0.0), VALUES);
    assert_eq!(played::<f64>(SampleFormat::F64, 0.0), VALUES.map(f64::from));
}
