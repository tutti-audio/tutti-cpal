//! A graph playing on an output device.

use crate::format::{DeviceSample, WithSample, with_format};
use crate::home::{self, Home, Lodging};
use crate::routing::Connection;
use crate::{OpenError, OpenErrorKind, Routing};
use cpal::traits::{DeviceTrait, StreamTrait};
use tutti_buffers::Sample;
use tutti_graph::{Float, RenderMode, Renderer, Samples};

/// A graph playing on an output device. Dropping it stops the stream and frees the renderer on
/// the dropping thread, waiting for the backend to end its thread, which some devices take
/// seconds over.
///
/// The stream's callback renders the graph straight into the device's buffer, however long it
/// is: the renderer cuts it into blocks of at most the graph's largest. Each callback first
/// writes the format's silence over the whole buffer, then the connected channels. Integer
/// formats are scaled, rounded half to even and clipped, as
/// [`Sample`](tutti_buffers::Sample) states; no dither is added.
pub struct Output<F: Float> {
    // First: the stream's callback goes before the channels it sends through.
    stream: cpal::Stream,
    // The renderer comes back here, and is freed with `Output`.
    _home: Home<Render<F>>,
}

impl<F: Float> core::fmt::Debug for Output<F> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Output").finish_non_exhaustive()
    }
}

impl<F: Float> Output<F> {
    /// Builds a stopped stream that renders `renderer` into `device`, with `config` and
    /// `format` as given, playing the graph's outputs as `routing` says.
    ///
    /// [`BufferSize::Fixed(512)`](cpal::BufferSize::Fixed) is a good `config.buffer_size` where
    /// the device takes it: cpal's default can be very long.
    ///
    /// # Errors
    ///
    /// The renderer back, with the reason: it was prepared for offline rendering, the rate is
    /// not the graph's, `routing` names a channel the stream does not have or one twice, the
    /// format is not supported, or cpal refused the stream.
    pub fn open(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        format: cpal::SampleFormat,
        routing: Routing,
        renderer: Renderer<F>,
    ) -> Result<Self, OpenError<Renderer<F>>> {
        let graph = renderer.config();
        if graph.mode() == RenderMode::Offline {
            return Err(OpenError::new(OpenErrorKind::Offline, renderer));
        }
        let rate = graph.sample_rate();
        if f64::from(config.sample_rate) != rate.get() {
            let kind = OpenErrorKind::Rate {
                device: config.sample_rate,
                graph: rate,
            };
            return Err(OpenError::new(kind, renderer));
        }
        let connections = match routing.resolve(config.channels) {
            Ok(connections) => connections,
            Err(kind) => return Err(OpenError::new(kind, renderer)),
        };
        let (mut home, lodging) = home::channel();
        let build = Build {
            device,
            config,
            lodging,
        };
        let stream = match with_format(format, build) {
            Ok(Ok(stream)) => stream,
            Ok(Err(error)) => {
                return Err(OpenError::new(OpenErrorKind::Stream(error), renderer));
            }
            Err(_) => return Err(OpenError::new(OpenErrorKind::Format(format), renderer)),
        };
        let render = Render {
            renderer,
            connections,
            width: usize::from(config.channels),
        };
        if let Err(render) = home.send(render) {
            // A backend that took the callback and dropped it has no stream to speak of.
            let error = cpal::Error::new(cpal::ErrorKind::StreamInvalidated);
            return Err(OpenError::new(
                OpenErrorKind::Stream(error),
                render.renderer,
            ));
        }
        Ok(Self {
            stream,
            _home: home,
        })
    }

    /// Starts or resumes the callback.
    ///
    /// # Errors
    ///
    /// cpal's, when the backend cannot start the stream.
    pub fn play(&self) -> Result<(), cpal::Error> {
        self.stream.play()
    }

    /// Pauses the callback.
    ///
    /// # Errors
    ///
    /// cpal's; some backends cannot pause.
    pub fn pause(&self) -> Result<(), cpal::Error> {
        self.stream.pause()
    }
}

/// What the callback renders with.
struct Render<F: Float> {
    renderer: Renderer<F>,
    connections: Vec<Connection>,
    /// Device channels in a frame.
    width: usize,
}

impl<F: Float> Render<F> {
    fn render<D: DeviceSample>(&mut self, data: &mut [D]) {
        let Self {
            renderer,
            connections,
            width,
        } = self;
        let width = (*width).max(1);
        let frames = data.len() / width;
        renderer.render(Samples::new(frames), |offset, key, planes| {
            let block = &mut data[offset.get() * width..];
            for connection in connections.iter().filter(|c| c.key == key) {
                let Some(plane) = planes.get_plane(connection.from) else {
                    continue;
                };
                let slots = block
                    .iter_mut()
                    .skip(usize::from(connection.to))
                    .step_by(width);
                for (slot, &value) in slots.zip(plane) {
                    let mut converted = [<D::Tutti as Sample>::SILENCE];
                    // The two slices are of one value each, so this does not fail.
                    let _ = tutti_buffers::convert(&[value], &mut converted);
                    *slot = D::from_tutti(converted[0]);
                }
            }
        });
    }
}

/// Builds the stream with the callback for one device format.
struct Build<'a, F: Float> {
    device: &'a cpal::Device,
    config: cpal::StreamConfig,
    lodging: Lodging<Render<F>>,
}

impl<F: Float> WithSample for Build<'_, F> {
    type Output = Result<cpal::Stream, cpal::Error>;

    fn with<D: DeviceSample>(self) -> Self::Output {
        let mut lodging = self.lodging;
        self.device.build_output_stream::<D, _, _>(
            self.config,
            move |data: &mut [D], _: &cpal::OutputCallbackInfo| {
                data.fill(D::silence());
                if let Some(render) = lodging.get() {
                    render.render(data);
                }
            },
            |_| {},
            None,
        )
    }
}
