//! Generic pub/sub over UDP multicast.

use crate::Transport;
use torc_protocol::{Frame, FrameHeader, TopicId};

/// Publisher for a specific topic.
pub struct Publisher {
    topic_id: TopicId,
    multicast_addr: [u8; 4],
    port: u16,
    sequence: u32,
}

impl Publisher {
    pub fn new(topic_id: TopicId, multicast_addr: [u8; 4], port: u16) -> Self {
        Self {
            topic_id,
            multicast_addr,
            port,
            sequence: 0,
        }
    }

    /// Publish a serde-serializable message.
    pub fn publish<T: Transport, M: serde::Serialize>(
        &mut self,
        transport: &mut T,
        msg: &M,
        now_us: u64,
    ) -> Result<(), T::Error> {
        let header = FrameHeader::new(self.topic_id, self.sequence, now_us);

        let mut buf = [0u8; 1472];
        let mut hdr_buf = [0u8; FrameHeader::SIZE];
        header.encode(&mut hdr_buf);
        buf[..FrameHeader::SIZE].copy_from_slice(&hdr_buf);
        let payload =
            postcard::to_slice(msg, &mut buf[FrameHeader::SIZE..]).expect("payload too large");
        let total = FrameHeader::SIZE + payload.len();

        transport.send(self.multicast_addr, self.port, &buf[..total])?;
        self.sequence = self.sequence.wrapping_add(1);
        Ok(())
    }
}

/// Subscriber buffer. Call `poll()` to check for new messages.
pub struct Subscriber {
    pub topic_id: TopicId,
    joined: bool,
    multicast_addr: [u8; 4],
    port: u16,
}

impl Subscriber {
    pub fn new(topic_id: TopicId, multicast_addr: [u8; 4], port: u16) -> Self {
        Self {
            topic_id,
            joined: false,
            multicast_addr,
            port,
        }
    }

    /// Ensure we've joined the multicast group.
    pub fn ensure_joined<T: Transport>(&mut self, transport: &mut T) -> Result<(), T::Error> {
        if !self.joined {
            transport.join_multicast(self.multicast_addr, self.port)?;
            self.joined = true;
        }
        Ok(())
    }

    /// Try to receive one message. Returns the raw frame if available.
    pub fn poll<'a, T: Transport>(
        &self,
        transport: &mut T,
        buf: &'a mut [u8],
    ) -> Result<Option<Frame<'a>>, T::Error> {
        if let Some(n) = transport.recv(buf)? {
            if let Some(frame) = Frame::from_bytes(&buf[..n]) {
                if frame.header.topic_id == self.topic_id {
                    return Ok(Some(frame));
                }
            }
        }
        Ok(None)
    }
}
