//! TORC wire protocol.
//!
//! Defines the frame header, topic registry, message types, and codec for
//! encoding/decoding TORC frames. This crate is `no_std` compatible — it can
//! run on ESP32 nodes and Linux hosts alike.

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod auth;
mod header;
mod messages;
mod topics;

pub use header::{Frame, FrameHeader, Flags};
pub use messages::*;
pub use topics::{Topic, TopicId};

/// Protocol magic byte.
pub const MAGIC: u8 = 0x7C;

/// Maximum payload size (fits in one Ethernet UDP datagram).
pub const MAX_PAYLOAD: usize = 1472 - core::mem::size_of::<FrameHeader>();
