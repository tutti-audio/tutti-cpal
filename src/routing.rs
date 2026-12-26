//! Which graph output channel plays on which device channel.

use crate::OpenErrorKind;
use tutti_buffers::ChannelCount;
use tutti_graph::NodeKey;

/// Which channel of which graph output plays on which device channel. Channels are counted
/// from 0. A device channel no connection names is silent.
///
/// Nothing is downmixed or summed: a fold-down, such as 5.1 to stereo, is a node of the graph,
/// and two connections to one device channel are refused when the stream opens.
///
/// # Examples
///
/// ```
/// use tutti_cpal::Routing;
/// use tutti_cpal::tutti_graph::NodeKey;
///
/// // A mono output on both front channels.
/// let speaker = NodeKey::new(1);
/// let routing = Routing::new().connect(speaker, 0, 0).connect(speaker, 0, 1);
/// ```
#[derive(Clone, Debug, Default)]
pub struct Routing {
    connections: Vec<Connection>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Connection {
    pub(crate) key: NodeKey,
    pub(crate) from: usize,
    pub(crate) to: u16,
}

impl Routing {
    /// No connection: every device channel is silent.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Graph output `key`, channels `0..channels`, on device channels `0..channels`.
    #[must_use]
    pub fn straight(key: NodeKey, channels: ChannelCount) -> Self {
        // A `ChannelCount` is at most `u16::MAX`.
        (0..=u16::MAX)
            .take(channels.count())
            .fold(Self::new(), |routing, channel| {
                routing.connect(key, channel, channel)
            })
    }

    /// Also plays channel `from` of graph output `key` on device channel `to`.
    #[must_use]
    pub fn connect(mut self, key: NodeKey, from: u16, to: u16) -> Self {
        self.connections.push(Connection {
            key,
            from: usize::from(from),
            to,
        });
        self
    }

    /// The connections, once each names a device channel of a stream of `width` channels and no
    /// two name one.
    pub(crate) fn resolve(&self, width: u16) -> Result<Vec<Connection>, OpenErrorKind> {
        let mut taken = vec![false; usize::from(width)];
        for connection in &self.connections {
            let channel = connection.to;
            let Some(taken) = taken.get_mut(usize::from(channel)) else {
                return Err(OpenErrorKind::Channel { channel, width });
            };
            if std::mem::replace(taken, true) {
                return Err(OpenErrorKind::Twice(channel));
            }
        }
        Ok(self.connections.clone())
    }
}
