//! cpal's errors as those of `tutti-audio-device`.

use tutti_audio_device::{DeviceError, DeviceErrorKind};

/// Returns `error` with its message.
// Copying a message allocates, and cpal can report from the audio thread. It is for a device that
// fails or changes, never for an xrun, which is counted before it gets here.
pub(crate) fn device_error(error: cpal::Error) -> DeviceError {
    use cpal::ErrorKind;
    let kind = match error.kind() {
        ErrorKind::DeviceNotAvailable => DeviceErrorKind::NotAvailable,
        ErrorKind::HostUnavailable => DeviceErrorKind::SystemNotAvailable,
        ErrorKind::StreamInvalidated => DeviceErrorKind::Invalidated,
        ErrorKind::DeviceBusy => DeviceErrorKind::Busy,
        ErrorKind::PermissionDenied => DeviceErrorKind::PermissionDenied,
        ErrorKind::UnsupportedConfig => DeviceErrorKind::UnsupportedConfig,
        ErrorKind::UnsupportedOperation => DeviceErrorKind::UnsupportedOperation,
        ErrorKind::DeviceChanged => DeviceErrorKind::Moved,
        ErrorKind::RealtimeDenied => DeviceErrorKind::RealtimeDenied,
        _ => DeviceErrorKind::Other,
    };
    match error.message() {
        Some(message) => DeviceError::new(kind).with_message(message.to_owned()),
        None => DeviceError::new(kind),
    }
}
