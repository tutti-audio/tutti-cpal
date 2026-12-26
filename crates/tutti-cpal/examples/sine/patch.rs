//! The graph of the `sine` and `unplug` examples.

use std::error::Error;
use tutti_cpal::tutti_audio_device::tutti_graph::{
    ChannelMap, Graph, NodeKey, Port, Renderer, SampleRate, Wire,
};
use tutti_nodes_oscillator::{Oscillator, OscillatorWave};
use tutti_units::{Amplitude, Hz};

/// The graph output to route to the speakers.
pub(crate) const SPEAKER: NodeKey = NodeKey::new(2);

/// The committed graph and the renderer the output takes.
pub(crate) struct Patch {
    pub(crate) renderer: Renderer<f32>,
    pub(crate) graph: Graph<f32>,
}

/// A mono sine of 440 Hz at -40 dBFS into [`SPEAKER`].
pub(crate) fn patch(rate: SampleRate) -> Result<Patch, Box<dyn Error>> {
    let parts = Graph::<f32>::builder().sample_rate(rate).build()?;
    let mut graph = parts.graph;

    let amplitude = Amplitude::new(0.01).ok_or("no amplitude")?;
    let (sine, _controls) = Oscillator::new(OscillatorWave::Sine, Hz::new(440.0), amplitude);
    let oscillator = NodeKey::new(1);
    let added = graph.add(oscillator, sine).map_err(|e| e.to_string())?;
    let [out] = added.audio_outputs().indices()?;
    let sink = graph.add_output(SPEAKER, ChannelMap::MONO)?;
    graph.connect(Wire::audio(Port::new(oscillator, out), sink))?;
    graph.commit()?;
    Ok(Patch {
        renderer: parts.renderer,
        graph,
    })
}
