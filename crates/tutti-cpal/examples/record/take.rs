//! One take from a device into a WAV file, from one transport beat to another.
//!
//! The input goes into a following inlet and from there into a tap, which stamps what it copies
//! with the graph's output frame. What the player did against output frame `f` reaches the tap
//! stamped `f` plus a delay, so the take is kept by stamps that much later.

use std::error::Error;
use std::io::{Seek, Write};
use std::ops::Range;
use std::time::Duration;
use tutti_cpal::tutti_buffers::{ChannelCount, ChannelMap, Interleaved, PlanesMut, SignalSpec};
use tutti_cpal::tutti_graph::{Frame, Graph, NodeKey, Port, SampleRate, Samples, Wire};
use tutti_cpal::tutti_nodes_inlet::{FollowReadings, FollowingInlet, OUTPUT_DELAY};
use tutti_cpal::web_time::Instant;
use tutti_cpal::{Event, Input, Output, Routing, StallTimer, cpal};
use tutti_nodes_gain::Gain;
use tutti_nodes_metronome::{Metronome, Publisher};
use tutti_nodes_tap::{AudioTap, AudioTapReader, Pull};
use tutti_tempo::TempoMap;
use tutti_timeline::{At, Command, Machine, Transport};
use tutti_units::{Beat, Bpm, Db};
use tutti_wav::Writer;

/// The beats the take starts and ends on: the second bar, after one bar of clicks.
pub(crate) const PUNCH_IN: Beat = Beat::new(4.0);
pub(crate) const PUNCH_OUT: Beat = Beat::new(8.0);

/// The frames the inlet's ring is kept at, more than a callback of either device brings, and
/// the frames it holds when full.
const TARGET: Samples = Samples::new(2048);
const CAPACITY: Samples = Samples::new(8192);

/// A device, the configuration to open it with and its sample format.
pub(crate) struct Side<'a> {
    pub(crate) device: &'a cpal::Device,
    pub(crate) config: cpal::StreamConfig,
    pub(crate) format: cpal::SampleFormat,
}

/// What a take is made of.
#[derive(Debug)]
pub(crate) struct Report {
    /// The frames of the take.
    pub(crate) frames: u64,
    /// Frames of it that never reached the file's writer, silent there.
    pub(crate) holes: u64,
    /// Frames the tap's ring refused, over the whole recording.
    pub(crate) tap_lost: u64,
    /// Device frames the inlet's ring had no room for, during the take.
    pub(crate) input_dropped: u64,
    /// Frames the inlet played as silence because the device had not brought them, during the
    /// take.
    pub(crate) inlet_lost: u64,
    /// Underruns and overruns of both streams.
    pub(crate) xruns: u64,
    /// The frames by which the take was found after the punches.
    pub(crate) delay: u64,
}

/// Where the take is in the tap's stamps, and the counts when it was found.
#[derive(Clone, Copy)]
struct Take {
    first: u64,
    delay: u64,
    input_dropped: u64,
    inlet_lost: u64,
}

/// Both streams, the graph between them and the file the take goes into.
pub(crate) struct Recorder<W: Write + Seek> {
    // Before `graph`: they hold the renderer and the inlet's writer.
    input: Input<f32>,
    output: Output<f32>,
    graph: Graph<f32>,
    machine: Machine,
    transport: Publisher<Transport>,
    inlet: FollowReadings,
    tap: AudioTapReader<f32>,
    file: Writer<W, f32>,
    rate: SampleRate,
    /// The output frames the punches fall on.
    punches: Range<u64>,
    take: Option<Take>,
    /// Frames of the take in the file, and how many of them are holes.
    written: u64,
    holes: u64,
    stall: StallTimer,
}

impl<W: Write + Seek> Recorder<W> {
    /// Starts both streams and the transport. `monitor` plays the input on the output at
    /// -20 dB; without it the output carries only the clicks.
    pub(crate) fn start(
        input: Side<'_>,
        output: Side<'_>,
        monitor: bool,
        file: W,
    ) -> Result<Self, Box<dyn Error>> {
        let rate = SampleRate::new(f64::from(output.config.sample_rate)).ok_or("no sample rate")?;
        let file = Writer::new(file, SignalSpec::new(ChannelMap::MONO, rate))?;
        let parts = Graph::<f32>::builder().sample_rate(rate).build()?;
        let mut graph = parts.graph;
        let tempo = TempoMap::constant(Bpm::new(120.0).ok_or("no tempo")?);
        let stopped = Transport::new(
            tempo,
            Default::default(),
            rate,
            graph.config().max_block().samples(),
        );
        let transport = Publisher::new(stopped.clone());

        let (inlet, writer, readings) =
            FollowingInlet::new(ChannelMap::MONO, CAPACITY, rate, TARGET);
        let (tap, reader) = AudioTap::new(ChannelMap::MONO, Samples::new(rate.get() as usize));
        let (metronome, controls) = Metronome::new(&transport);
        controls.level.store(Db::new(-20.0));
        let [mic, record, click, speaker, level] = [1, 2, 3, 4, 5].map(NodeKey::new);

        let added = graph.add(mic, inlet).map_err(|e| e.to_string())?;
        let [mic_out] = added.audio_outputs().indices()?;
        let added = graph.add(record, tap).map_err(|e| e.to_string())?;
        let [record_in] = added.audio_inputs().indices()?;
        let added = graph.add(click, metronome).map_err(|e| e.to_string())?;
        let [click_out] = added.audio_outputs().indices()?;
        let sink = graph.add_output(speaker, ChannelMap::MONO)?;
        graph.connect(Wire::audio(
            Port::new(mic, mic_out),
            Port::new(record, record_in),
        ))?;
        graph.connect(Wire::audio(Port::new(click, click_out), sink))?;
        if monitor {
            let (gain, _controls) = Gain::new(ChannelMap::MONO, Db::new(-20.0));
            let added = graph.add(level, gain).map_err(|e| e.to_string())?;
            let [level_in, _control] = added.audio_inputs().indices()?;
            let [level_out] = added.audio_outputs().indices()?;
            graph.connect(Wire::audio(
                Port::new(mic, mic_out),
                Port::new(level, level_in),
            ))?;
            // Two wires into one port are summed.
            graph.connect(Wire::audio(Port::new(level, level_out), sink))?;
        }
        graph.commit()?;

        let mut routing = Routing::new();
        for channel in 0..output.config.channels.min(2) {
            routing = routing.connect(speaker, 0, channel);
        }
        let playing = Output::open(
            output.device,
            output.config,
            output.format,
            routing,
            parts.renderer,
        )?;
        let recording = Input::open(input.device, input.config, input.format, &[0], writer)?;
        recording.play()?;
        playing.play()?;

        // The play starts on the first frame no node has rendered, and the punches are asked of
        // the transport that will be in force then.
        let from = playing
            .status()
            .earliest_frame(graph.output_latency().get());
        let mut machine = Machine::new(stopped);
        let play = Command::Play { at: At::NextBlock };
        if let Some(snapshot) = machine.command(play, from)? {
            transport.publish(snapshot.clone());
        }
        let snapshot = machine.transport().at(from);
        let punch_in = snapshot
            .next_frame_at(PUNCH_IN, from)
            .ok_or("no punch in")?;
        let punch_out = snapshot
            .next_frame_at(PUNCH_OUT, punch_in)
            .ok_or("no punch out")?;

        Ok(Self {
            input: recording,
            output: playing,
            graph,
            machine,
            transport,
            inlet: readings,
            tap: reader,
            file,
            rate,
            punches: punch_in.get()..punch_out.get(),
            take: None,
            written: 0,
            holes: 0,
            stall: StallTimer::new(Duration::from_secs(2)),
        })
    }

    /// Drains the tap into the file, and says whether the take is complete. Call it regularly:
    /// the tap's ring holds a second.
    pub(crate) fn tick(&mut self, now: Instant) -> Result<bool, Box<dyn Error>> {
        for stream in [self.output.try_recv(), self.input.try_recv()] {
            if let Ok(event @ (Event::Lost(_) | Event::Panicked)) = stream {
                return Err(format!("a stream is gone: {event:?}").into());
            }
        }
        let status = self.output.status();
        if self.stall.poll(status.callbacks, now) {
            return Err("the output stopped calling back".into());
        }
        if let Some(snapshot) = self.machine.advance(status.rendered) {
            self.transport.publish(snapshot.clone());
        }
        self.graph.reclaim();

        let mut block = [0.0_f32; 512];
        loop {
            let into = PlanesMut::new(&mut block, ChannelCount::MONO)?;
            let Pull::Ready(span) = self.tap.pull(into) else {
                break;
            };
            self.keep(span.start, &block[..span.frames.get()])?;
        }
        Ok(self.written == self.punches.end - self.punches.start)
    }

    /// The frames from an output frame to the stamp of what was played against it: out to the
    /// speaker, in from the microphone, and through the inlet's ring and resampler. The ring is
    /// measured, not taken as its target: the loop moves it there at 1000 ppm at most, so it is
    /// short of the target for the first minute of a stream. A device callback brings its frames
    /// at once, and the input states its latency for the first of them, so the newest in the
    /// ring is on average half a callback newer than these add up to. The result is good to
    /// about a callback of either device.
    fn delay(&self) -> u64 {
        let frames = |latency: Option<Duration>| {
            latency.map_or(0, |d| (d.as_secs_f64() * self.rate.get()).round() as u64)
        };
        let input = self.input.status();
        let period = input.frames / input.callbacks.max(1);
        let there_and_back = frames(self.output.status().latency) + frames(input.latency);
        let inlet = self.inlet.fill().get() + OUTPUT_DELAY.get();
        (there_and_back + inlet as u64).saturating_sub(period / 2)
    }

    /// Writes what of `samples`, stamped from `start` on, belongs to the take.
    fn keep(&mut self, start: Frame, samples: &[f32]) -> Result<(), Box<dyn Error>> {
        let (start, end) = (start.get(), start.get() + samples.len() as u64);
        // The take begins no earlier than the punch, and by then both streams have reported.
        if end <= self.punches.start {
            return Ok(());
        }
        let take = match self.take {
            Some(take) => take,
            None => {
                let delay = self.delay();
                *self.take.insert(Take {
                    first: self.punches.start + delay,
                    delay,
                    input_dropped: self.input.status().dropped,
                    inlet_lost: self.inlet.losses().lost,
                })
            }
        };
        let length = self.punches.end - self.punches.start;
        // Frames the tap refused stay where they were, as silence.
        let mut missing = start
            .saturating_sub(take.first + self.written)
            .min(length - self.written);
        self.written += missing;
        self.holes += missing;
        let silence = [0.0_f32; 512];
        while missing > 0 {
            let run = missing.min(silence.len() as u64);
            self.file
                .encode(Interleaved::mono(&silence[..run as usize]))?;
            missing -= run;
        }
        let from = (take.first + self.written).max(start);
        let to = end.min(take.first + length);
        if from < to {
            let samples = &samples[(from - start) as usize..(to - start) as usize];
            self.file.encode(Interleaved::mono(samples))?;
            self.written += to - from;
        }
        Ok(())
    }

    /// Ends the file and both streams.
    pub(crate) fn finish(self) -> Result<(W, Report), Box<dyn Error>> {
        let (output, input) = (self.output.status(), self.input.status());
        let take = self.take.ok_or("nothing was recorded")?;
        let report = Report {
            frames: self.written,
            holes: self.holes,
            tap_lost: self.tap.losses().lost,
            input_dropped: input.dropped - take.input_dropped,
            inlet_lost: self.inlet.losses().lost - take.inlet_lost,
            xruns: output.xruns + input.xruns,
            delay: take.delay,
        };
        Ok((self.file.finish()?, report))
    }
}
