//! Node discovery via TORC announce messages.
//!
//! Every node publishes an [`Announce`] on the `/torc/announce` topic at boot
//! and every 5 seconds. Peers (especially the brain) listen to discover new
//! nodes joining the network.

use crate::{Node, Transport};
use torc_protocol::{Announce, FrameHeader, Topic};

const ANNOUNCE_INTERVAL_US: u64 = 5_000_000; // 5 seconds

/// Discovery publisher. Call `tick()` periodically.
pub struct DiscoveryPublisher {
    last_announce_us: u64,
    sequence: u32,
}

impl DiscoveryPublisher {
    pub fn new() -> Self {
        Self {
            last_announce_us: 0,
            sequence: 0,
        }
    }

    /// Tick the discovery publisher. Sends an announce if enough time has passed.
    pub fn tick<T: Transport>(
        &mut self,
        node: &Node,
        transport: &mut T,
        now_us: u64,
    ) -> Result<(), T::Error> {
        let first = self.last_announce_us == 0;
        let elapsed = now_us.saturating_sub(self.last_announce_us);

        if !first && elapsed < ANNOUNCE_INTERVAL_US {
            return Ok(());
        }

        let msg = Announce {
            node_id: node.id,
            name: node.name.clone(),
            role: node.role.clone(),
            fw_version: node.fw_version,
            capabilities: node.capabilities,
            uptime_s: node.uptime_s(now_us),
        };

        let topic = Topic::Announce;
        let header = FrameHeader::new(topic.id(), self.sequence, now_us);

        let mut buf = [0u8; 256];
        let mut hdr_buf = [0u8; FrameHeader::SIZE];
        header.encode(&mut hdr_buf);
        buf[..FrameHeader::SIZE].copy_from_slice(&hdr_buf);
        let payload = postcard::to_slice(&msg, &mut buf[FrameHeader::SIZE..]).unwrap();
        let total_len = FrameHeader::SIZE + payload.len();

        transport.send(topic.multicast_addr(), topic.port(), &buf[..total_len])?;

        self.sequence = self.sequence.wrapping_add(1);
        self.last_announce_us = now_us;
        Ok(())
    }
}

impl Default for DiscoveryPublisher {
    fn default() -> Self {
        Self::new()
    }
}
