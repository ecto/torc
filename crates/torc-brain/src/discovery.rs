//! Brain-side node discovery listener.

use std::collections::HashMap;
use torc_protocol::{Announce, NodeId};

/// Tracks all discovered nodes.
pub struct DiscoveryListener {
    pub nodes: HashMap<NodeId, DiscoveredNode>,
}

pub struct DiscoveredNode {
    pub announce: Announce,
    pub first_seen_us: u64,
    pub last_seen_us: u64,
}

impl DiscoveryListener {
    pub fn new() -> Self {
        Self {
            nodes: HashMap::new(),
        }
    }

    /// Process an announce message.
    pub fn on_announce(&mut self, announce: Announce, now_us: u64) {
        let entry = self.nodes.entry(announce.node_id).or_insert(DiscoveredNode {
            announce: announce.clone(),
            first_seen_us: now_us,
            last_seen_us: now_us,
        });
        entry.announce = announce;
        entry.last_seen_us = now_us;
    }

    /// Get nodes that haven't been seen recently.
    pub fn stale_nodes(&self, now_us: u64, timeout_us: u64) -> Vec<NodeId> {
        self.nodes
            .iter()
            .filter(|(_, n)| now_us.saturating_sub(n.last_seen_us) > timeout_us)
            .map(|(id, _)| *id)
            .collect()
    }
}

impl Default for DiscoveryListener {
    fn default() -> Self {
        Self::new()
    }
}
