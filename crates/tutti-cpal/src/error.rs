//! cpal's errors as those of `tutti-audio-device`.

use tutti_audio_device::{DeviceError, DeviceErrorKind};

/// Returns `error` with its message.
// cpal gives no way to take the message out, and copying it allocates, maybe on the audio thread.
// cpal made it there too, and the device has failed or changed by then. An xrun, which can come at
// any time while it plays, is counted before it gets here.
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
    let kind_only = DeviceError::new(kind);
    match (error.message(), error.kind()) {
        (Some(message), _) => kind_only.with_message(message.to_owned()),
        (None, ErrorKind::ResourceExhausted) => {
            kind_only.with_message("the system has no thread or memory left for it")
        }
        (None, ErrorKind::InvalidInput) => kind_only.with_message("the settings are not valid"),
        (None, _) => kind_only,
    }
}
