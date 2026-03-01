//! TORC node framework.
//!
//! Provides the building blocks for a TORC network participant:
//!
//! - **Discovery**: announce this node on the network, browse for peers.
//! - **Pub/Sub**: publish and subscribe to topics via UDP multicast.
//! - **Heartbeat**: publish periodic heartbeats, monitor peer liveness.
//! - **Time sync**: synchronize clocks from brain's time beacon.
//! - **Config**: receive role assignments over the wire.
//! - **OTA**: receive firmware updates over the network.
//!
//! This crate provides the core logic. Platform-specific networking (socket
//! creation, multicast join) is injected via the [`Transport`] trait.

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod config;
pub mod discovery;
pub mod heartbeat;
pub mod ota;
pub mod pubsub;
pub mod time;

use torc_protocol::{Capabilities, NodeId};

/// A TORC node's identity and state.
pub struct Node {
    pub id: NodeId,
    pub name: Option<alloc::string::String>,
    pub role: Option<alloc::string::String>,
    pub capabilities: Capabilities,
    pub fw_version: u32,
    boot_time_us: u64,
}

impl Node {
    pub fn new(id: NodeId, capabilities: Capabilities, fw_version: u32, now_us: u64) -> Self {
        Self {
            id,
            name: None,
            role: None,
            capabilities,
            fw_version,
            boot_time_us: now_us,
        }
    }

    pub fn uptime_s(&self, now_us: u64) -> u32 {
        ((now_us - self.boot_time_us) / 1_000_000) as u32
    }
}

/// Platform-abstracted network transport. Implemented per-platform (std sockets,
/// smoltcp, ESP-IDF lwIP, etc.).
pub trait Transport {
    type Error: core::fmt::Debug;

    /// Join a multicast group.
    fn join_multicast(&mut self, addr: [u8; 4], port: u16) -> Result<(), Self::Error>;

    /// Send a UDP datagram to a multicast group.
    fn send(&mut self, addr: [u8; 4], port: u16, data: &[u8]) -> Result<(), Self::Error>;

    /// Receive a UDP datagram (non-blocking). Returns (bytes_read, source) or None.
    fn recv(&mut self, buf: &mut [u8]) -> Result<Option<usize>, Self::Error>;
}
