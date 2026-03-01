//! Heartbeat publisher and peer liveness monitor.

use crate::{Node, Transport};
use torc_protocol::{FrameHeader, Heartbeat, NodeStatus, Topic};

const HEARTBEAT_INTERVAL_US: u64 = 100_000; // 10 Hz

pub struct HeartbeatPublisher {
    last_beat_us: u64,
    sequence: u32,
    pub status: NodeStatus,
    pub error_code: u16,
}

impl HeartbeatPublisher {
    pub fn new() -> Self {
        Self {
            last_beat_us: 0,
            sequence: 0,
            status: NodeStatus::Idle,
            error_code: 0,
        }
    }

    pub fn tick<T: Transport>(
        &mut self,
        node: &Node,
        transport: &mut T,
        now_us: u64,
        cpu_load: u8,
    ) -> Result<(), T::Error> {
        if now_us.saturating_sub(self.last_beat_us) < HEARTBEAT_INTERVAL_US {
            return Ok(());
        }

        let msg = Heartbeat {
            node_id: node.id,
            status: self.status,
            error_code: self.error_code,
            cpu_load,
        };

        let topic = Topic::Heartbeat;
        let header = FrameHeader::new(topic.id(), self.sequence, now_us);

        let mut buf = [0u8; 64];
        let mut hdr_buf = [0u8; FrameHeader::SIZE];
        header.encode(&mut hdr_buf);
        buf[..FrameHeader::SIZE].copy_from_slice(&hdr_buf);
        let payload = postcard::to_slice(&msg, &mut buf[FrameHeader::SIZE..]).unwrap();
        let total_len = FrameHeader::SIZE + payload.len();

        transport.send(topic.multicast_addr(), topic.port(), &buf[..total_len])?;

        self.sequence = self.sequence.wrapping_add(1);
        self.last_beat_us = now_us;
        Ok(())
    }
}

impl Default for HeartbeatPublisher {
    fn default() -> Self {
        Self::new()
    }
}
