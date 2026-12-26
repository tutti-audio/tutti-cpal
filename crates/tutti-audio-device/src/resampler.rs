//! Conversion from the graph's sample rate to the device's.

use crate::routing::Connection;
use rubato::audioadapter_buffers::direct::SequentialSliceOfVecs;
use rubato::{
    Async, FixedAsync, Indexing, Resampler as _, Resizable, SincInterpolationParameters,
    WindowFunction,
};
use std::time::Duration;
use tutti_graph::{Float, NodeKey, SampleRate};

/// The most device frames converted at once.
pub(crate) const MAX_FRAMES: usize = 1024;

/// The length of the filter, in frames of the lower rate.
const FILTER_LEN: usize = 256;

/// The most frames of the graph for one of the device. The filter is as many times longer, and so
/// are the buffers.
const MAX_STEP: f64 = 64.0;

/// The silent frames in front of the graph's first one.
///
/// Two make the frames that the graph has rendered for the device's enough for the filter. The
/// third is for the filter's position, a float whose rounding adds up: by a few thousandths of a
/// frame in a day.
const MARGIN: usize = 3;

/// The number of graph frames for each number of device frames, in whole numbers, so that it does
/// not drift however long the stream plays.
#[derive(Clone, Copy, Debug)]
struct Steps {
    graph: u64,
    device: u64,
    /// The part of a graph frame that the device is ahead, in `device`ths.
    ahead: u64,
}

impl Steps {
    /// Returns `None` if a rate is not a whole number of hertz.
    fn new(graph: SampleRate, device: SampleRate) -> Option<Self> {
        // A rate is above zero, so a whole one is at least 1.
        let whole = |rate: SampleRate| {
            let hertz = rate.get();
            (hertz.fract() == 0.0 && hertz <= f64::from(u32::MAX)).then_some(hertz as u64)
        };
        Some(Self {
            graph: whole(graph)?,
            device: whole(device)?,
            ahead: 0,
        })
    }

    /// The graph frames for the next `frames` of the device.
    fn frames(self, frames: usize) -> usize {
        ((self.ahead + frames as u64 * self.graph) / self.device) as usize
    }

    /// The most graph frames that `frames` of the device can take.
    fn max_frames(self, frames: usize) -> usize {
        (frames as u64 * self.graph).div_ceil(self.device) as usize
    }

    fn advance(&mut self, frames: usize) {
        self.ahead = (self.ahead + frames as u64 * self.graph) % self.device;
    }
}

/// Converts the channels of the graph that play on the device.
pub(crate) struct Resampler<F: Float> {
    filter: Box<dyn Filter<F>>,
    steps: Steps,
    rate: SampleRate,
    /// The frames of the graph by which the output is late.
    delay: f64,
    /// The channels of the graph's outputs, each once.
    sources: Vec<(NodeKey, usize)>,
    /// The graph's frames of each source.
    input: Vec<Vec<F>>,
    /// The frames in `input` that the filter has not taken yet.
    waiting: usize,
    /// The device's frames of each source.
    output: Vec<Vec<F>>,
    /// The frames in `output`.
    frames: usize,
}

impl<F: Float> Resampler<F> {
    /// Returns `None` if a rate is not a whole number of hertz, or if the graph's is more
    /// than [`MAX_STEP`] times the device's.
    pub(crate) fn new(
        graph: SampleRate,
        device: SampleRate,
        connections: &[Connection],
    ) -> Option<Self>
    where
        F: rubato::Sample,
    {
        let steps = Steps::new(graph, device)?;
        let step = graph.get() / device.get();
        if step > MAX_STEP {
            return None;
        }
        let mut sources = Vec::new();
        for connection in connections {
            let source = (connection.key, connection.from);
            if !sources.contains(&source) {
                sources.push(source);
            }
        }
        // `rubato` rounds the length up to a multiple of 8 too.
        let filter_len = ((FILTER_LEN as f64 * step.max(1.0)).ceil() as usize).next_multiple_of(8);
        let filter = Async::<F>::new_sinc(
            device.get() / graph.get(),
            1.0,
            &SincInterpolationParameters::new(filter_len, WindowFunction::BlackmanHarris2),
            MAX_FRAMES,
            sources.len().max(1),
            FixedAsync::Output,
        )
        .ok()?;
        let channel = |frames| vec![vec![F::SILENCE; frames]; sources.len().max(1)];
        Some(Self {
            filter: Box::new(filter),
            steps,
            rate: graph,
            // The filter is centred on its middle, and its first value is one device frame in.
            delay: (filter_len / 2 + MARGIN) as f64 - step,
            input: channel(MARGIN + steps.max_frames(MAX_FRAMES)),
            waiting: MARGIN,
            output: channel(MAX_FRAMES),
            frames: 0,
            sources,
        })
    }

    /// The graph frames for the next `frames` of the device.
    pub(crate) fn frames(&self, frames: usize) -> usize {
        self.steps.frames(frames)
    }

    /// The most graph frames that `frames` of the device can take.
    pub(crate) fn max_frames(&self, frames: usize) -> usize {
        self.steps.max_frames(frames)
    }

    /// How long after the device's next frame the graph's next frame is heard.
    pub(crate) fn delay(&self) -> Duration {
        let ahead = self.steps.ahead as f64 / self.steps.device as f64;
        Duration::from_secs_f64((self.delay - ahead) / self.rate.get())
    }

    /// Gives `render` the channels to fill with the graph's next frames, which are silent, and
    /// converts them to the next `frames` of the device, at most [`MAX_FRAMES`].
    pub(crate) fn process(
        &mut self,
        frames: usize,
        render: impl FnOnce(usize, &mut Channels<'_, F>),
    ) {
        self.frames = frames;
        if frames == 0 {
            return;
        }
        let new = self.steps.frames(frames);
        self.steps.advance(frames);
        let end = self.waiting + new;
        for channel in &mut self.input {
            channel[self.waiting..end].fill(F::SILENCE);
        }
        if new > 0 {
            let mut channels = Channels {
                sources: &self.sources,
                input: &mut self.input,
                start: self.waiting,
            };
            render(new, &mut channels);
        }
        let taken = self
            .filter
            .process(&self.input, end, &mut self.output, frames);
        for channel in &mut self.input {
            channel.copy_within(taken..end, 0);
        }
        self.waiting = end - taken;
    }

    /// The device's frames of the source of `connection`, from the last [`process`](Self::process).
    pub(crate) fn output(&self, connection: &Connection) -> &[F] {
        let source = (connection.key, connection.from);
        let index = self.sources.iter().position(|other| *other == source);
        index.map_or(&[], |index| &self.output[index][..self.frames])
    }
}

/// The channels that the graph's next frames are written to.
pub(crate) struct Channels<'a, F> {
    sources: &'a [(NodeKey, usize)],
    input: &'a mut [Vec<F>],
    start: usize,
}

impl<F: Float> Channels<'_, F> {
    /// Copies `values`, which start at frame `offset`, if they are those of a source.
    pub(crate) fn write(&mut self, key: NodeKey, channel: usize, offset: usize, values: &[F]) {
        let source = (key, channel);
        if let Some(index) = self.sources.iter().position(|other| *other == source) {
            let start = self.start + offset;
            self.input[index][start..start + values.len()].copy_from_slice(values);
        }
    }
}

/// The filter, without `rubato`'s bound on the float, so that a stream that converts nothing does
/// not need it.
trait Filter<F>: Send {
    /// Fills `frames` frames of `output` and returns how many of the `available` frames of `input`
    /// it took.
    fn process(
        &mut self,
        input: &[Vec<F>],
        available: usize,
        output: &mut [Vec<F>],
        frames: usize,
    ) -> usize;
}

impl<F: Float + rubato::Sample> Filter<F> for Async<F> {
    fn process(
        &mut self,
        input: &[Vec<F>],
        available: usize,
        output: &mut [Vec<F>],
        frames: usize,
    ) -> usize {
        self.set_chunk_size(frames)
            .expect("there are at most `MAX_FRAMES` frames");
        let needed = self.input_frames_next();
        debug_assert!(needed <= available, "{needed} of {available} frames");
        let indexing = Indexing::new().partial_len(available.min(needed));
        let channels = input.len();
        let input = SequentialSliceOfVecs::new(input, channels, available)
            .expect("the channels have these frames");
        let mut output = SequentialSliceOfVecs::new_mut(output, channels, frames)
            .expect("the channels have these frames");
        let (taken, _) = self
            .process_into_buffer(&input, &mut output, Some(&indexing))
            .expect("the channels have the size of the filter");
        taken.min(available)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rounding of the filter's position takes hours to add up, so a frame has to be left over
    /// for it from the start.
    #[test]
    fn a_frame_is_always_left_over() {
        let connections = [Connection {
            key: NodeKey::new(1),
            from: 0,
            to: 0,
        }];
        for device in [8_000, 44_100, 47_999, 48_001, 96_000, 384_001] {
            let graph = SampleRate::HZ_48000;
            let rate = SampleRate::new(f64::from(device)).unwrap();
            let mut resampler = Resampler::<f32>::new(graph, rate, &connections).unwrap();
            for frames in [1, 480, 7, 1_024, 64].into_iter().cycle().take(100) {
                resampler.process(frames, |_, _| {});
                assert!(resampler.waiting >= 1, "at {device} Hz");
            }
        }
    }
}
