//! The graph between the microphone and the speakers.

use std::error::Error;
use tutti_cpal::tutti_audio_device::tutti_graph::{
    ChannelMap, Graph, NodeKey, Port, Renderer, SampleRate, Samples, Wire,
};
use tutti_cpal::tutti_audio_device::tutti_nodes_inlet::{
    FollowReadings, FollowingInlet, InletWriter,
};
use tutti_nodes_gain::Gain;
use tutti_units::Db;

/// The graph output to route to the speakers.
pub(crate) const SPEAKER: NodeKey = NodeKey::new(3);

/// The committed graph, the renderer the output takes, the writer the input pushes into and
/// what the inlet reads.
pub(crate) struct Patch {
    pub(crate) renderer: Renderer<f32>,
    pub(crate) graph: Graph<f32>,
    pub(crate) writer: InletWriter<f32>,
    pub(crate) inlet: FollowReadings,
}

/// A mono inlet through a gain of -20 dB to [`SPEAKER`].
pub(crate) fn patch(rate: SampleRate) -> Result<Patch, Box<dyn Error>> {
    let parts = Graph::<f32>::builder().sample_rate(rate).build()?;
    let mut graph = parts.graph;

    // The inlet starts once its ring has 2048 frames, and the delay it adds is about that. The
    // figure covers an input callback, a whole output callback and the 48 frames a drift of
    // 1000 ppm moves in a second, so it is enough for callbacks that add up to 2000 frames.
    // With larger ones the ring can run dry, which is heard as gaps and counted as lost.
    let (inlet, writer, readings) = FollowingInlet::new(
        ChannelMap::MONO,
        Samples::new(8192),
        rate,
        Samples::new(2048),
    );
    let (gain, _controls) = Gain::new(ChannelMap::MONO, Db::new(-20.0));
    let (mic, level) = (NodeKey::new(1), NodeKey::new(2));
    let added = graph.add(mic, inlet).map_err(|e| e.to_string())?;
    let [mic_out] = added.audio_outputs().indices()?;
    let added = graph.add(level, gain).map_err(|e| e.to_string())?;
    // A gain's second input moves its level.
    let [level_in, _control] = added.audio_inputs().indices()?;
    let [level_out] = added.audio_outputs().indices()?;
    let sink = graph.add_output(SPEAKER, ChannelMap::MONO)?;
    graph.connect(Wire::audio(
        Port::new(mic, mic_out),
        Port::new(level, level_in),
    ))?;
    graph.connect(Wire::audio(Port::new(level, level_out), sink))?;
    graph.commit()?;
    Ok(Patch {
        renderer: parts.renderer,
        graph,
        writer,
        inlet: readings,
    })
}
