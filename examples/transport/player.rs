//! A metronome under a transport: the two frames a [`Machine`] is given.

use std::error::Error;
use tutti_cpal::cpal;
use tutti_cpal::tutti_graph::{ChannelMap, Graph, NodeKey, Port, SampleRate, Wire};
use tutti_cpal::{Output, Routing, Status};
use tutti_nodes_metronome::{Metronome, MetronomeControls, Publisher};
use tutti_tempo::TempoMap;
use tutti_timeline::{Command, Machine, Transport};
use tutti_units::{Bpm, Db};

/// A metronome playing on a device, and the transport it follows.
pub(crate) struct Player {
    // Before `graph`: it holds the renderer, which goes first.
    output: Output<f32>,
    graph: Graph<f32>,
    machine: Machine,
    /// The cell the metronome reads the transport from.
    transport: Publisher<Transport>,
    metronome: MetronomeControls,
}

impl Player {
    /// A stopped transport at 120 beats a minute, its clicks at -20 dB on the first two
    /// channels of `device`.
    pub(crate) fn open(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        format: cpal::SampleFormat,
    ) -> Result<Self, Box<dyn Error>> {
        let rate = SampleRate::new(f64::from(config.sample_rate)).ok_or("no sample rate")?;
        let parts = Graph::<f32>::builder().sample_rate(rate).build()?;
        let mut graph = parts.graph;
        let tempo = TempoMap::constant(Bpm::new(120.0).ok_or("no tempo")?);
        let start = Transport::new(
            tempo,
            Default::default(),
            rate,
            graph.config().max_block().samples(),
        );
        let transport = Publisher::new(start.clone());

        let (metronome, controls) = Metronome::new(&transport);
        controls.level.store(Db::new(-20.0));
        let (click, speaker) = (NodeKey::new(1), NodeKey::new(2));
        let added = graph.add(click, metronome).map_err(|e| e.to_string())?;
        let [out] = added.audio_outputs().indices()?;
        let sink = graph.add_output(speaker, ChannelMap::MONO)?;
        graph.connect(Wire::audio(Port::new(click, out), sink))?;
        graph.commit()?;

        let mut routing = Routing::new();
        for channel in 0..config.channels.min(2) {
            routing = routing.connect(speaker, 0, channel);
        }
        let output = Output::open(device, config, format, routing, parts.renderer)?;
        output.play()?;
        Ok(Self {
            output,
            graph,
            machine: Machine::new(start),
            transport,
            metronome: controls,
        })
    }

    /// Queues `command` and publishes the transport that holds it.
    pub(crate) fn send(&mut self, command: Command) -> Result<(), Box<dyn Error>> {
        // The first frame no node has rendered: past the callbacks that may run before the
        // snapshot is published, and past the graph's own latency.
        let latency = self.graph.output_latency().get();
        let from = self.output.status().earliest_frame(latency);
        if let Some(transport) = self.machine.command(command, from)?.transport {
            self.transport.publish(transport.clone());
        }
        Ok(())
    }

    /// Lets the machine forget what every node has rendered. Call it regularly: a command
    /// stays in the machine's queue until this passes its frame.
    pub(crate) fn tick(&mut self) {
        if let Some(transport) = self.machine.advance(self.output.status().rendered) {
            self.transport.publish(transport.clone());
        }
        self.graph.reclaim();
    }

    pub(crate) fn status(&self) -> Status {
        self.output.status()
    }

    /// Commands that named a time already past, and transport changes the metronome was told
    /// of after it had rendered their frame.
    pub(crate) fn late(&self) -> (u64, u64) {
        let lost = self.metronome.readings.transport_losses.get().lost;
        (self.machine.late_commands(), lost)
    }
}
