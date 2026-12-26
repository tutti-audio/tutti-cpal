//! Which graph output channel plays on which device channel.

use crate::OpenErrorKind;
use tutti_buffers::ChannelCount;
use tutti_graph::NodeKey;

/// A list of which graph outputs play on which channels of the device.
///
/// A graph has named outputs, each found by its [`NodeKey`] and each with one or more channels. A
/// device has numbered channels: on a stereo device, 0 is usually left and 1 right. All channels
/// are counted from 0, and a device channel that nothing is connected to is silent.
///
/// Nothing is mixed here. To play two sounds on one channel, or to fold 5.1 down to stereo, add
/// them together with nodes in the graph: a `Routing` that names one device channel twice is
/// refused when the stream opens.
///
/// # Examples
///
/// A one-channel output in both the left and the right channel:
///
/// ```
/// use tutti_audio_device::Routing;
/// use tutti_audio_device::tutti_graph::NodeKey;
///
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
    /// Creates a routing with no connections, under which every device channel is silent.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a routing that plays graph output `key` channel for channel: its channel 0 on device
    /// channel 0, its channel 1 on device channel 1, and so on for `channels` channels.
    ///
    /// # Examples
    ///
    /// A stereo output on a stereo device:
    ///
    /// ```
    /// use tutti_audio_device::Routing;
    /// use tutti_audio_device::tutti_buffers::ChannelCount;
    /// use tutti_audio_device::tutti_graph::NodeKey;
    ///
    /// let routing = Routing::straight(NodeKey::new(1), ChannelCount::STEREO);
    /// ```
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
    ///
    /// The device channel is checked when the stream opens. The graph's side is not: while the
    /// graph has no output `key`, or that output has no channel `from`, the device channel is
    /// silent and [`Status::unrouted`](crate::Status::unrouted) counts it.
    ///
    /// # Examples
    ///
    /// A stereo output with left and right swapped:
    ///
    /// ```
    /// use tutti_audio_device::Routing;
    /// use tutti_audio_device::tutti_graph::NodeKey;
    ///
    /// let music = NodeKey::new(1);
    /// let swapped = Routing::new().connect(music, 0, 1).connect(music, 1, 0);
    /// ```
    #[must_use]
    pub fn connect(mut self, key: NodeKey, from: u16, to: u16) -> Self {
        self.connections.push(Connection {
            key,
            from: usize::from(from),
            to,
        });
        self
    }

    /// The connections, once each names a device channel of a stream of `channels` and no
    /// two name one.
    pub(crate) fn resolve(&self, channels: ChannelCount) -> Result<Vec<Connection>, OpenErrorKind> {
        let mut taken = vec![false; channels.count()];
        for connection in &self.connections {
            let channel = connection.to;
            let Some(taken) = taken.get_mut(usize::from(channel)) else {
                return Err(OpenErrorKind::Channel { channel, channels });
            };
            if std::mem::replace(taken, true) {
                return Err(OpenErrorKind::Twice(channel));
            }
        }
        Ok(self.connections.clone())
    }
}
