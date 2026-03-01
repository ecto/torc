//! Heartbeat watchdog with PoE kill capability.

use std::collections::HashMap;
use torc_protocol::{Heartbeat, NodeId};

/// Monitors heartbeats from all nodes. Can trigger PoE power kill on timeout.
pub struct Watchdog {
    /// Last heartbeat time per node.
    last_seen: HashMap<NodeId, u64>,
    /// Timeout before declaring a node dead (microseconds).
    pub timeout_us: u64,
}

impl Watchdog {
    pub fn new(timeout_us: u64) -> Self {
        Self {
            last_seen: HashMap::new(),
            timeout_us,
        }
    }

    /// Record a heartbeat from a node.
    pub fn on_heartbeat(&mut self, heartbeat: &Heartbeat, now_us: u64) {
        self.last_seen.insert(heartbeat.node_id, now_us);
    }

    /// Check for timed-out nodes. Returns list of dead node IDs.
    pub fn check(&self, now_us: u64) -> Vec<NodeId> {
        self.last_seen
            .iter()
            .filter(|(_, &last)| now_us.saturating_sub(last) > self.timeout_us)
            .map(|(id, _)| *id)
            .collect()
    }
}
