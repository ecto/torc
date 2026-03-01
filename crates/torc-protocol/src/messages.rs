//! Message types for each topic.
//!
//! All types derive `serde::Serialize` + `serde::Deserialize` for wire encoding
//! via postcard (no_std) or any other serde-compatible format.

use serde::{Deserialize, Serialize};

/// Node identifier — 6-byte MAC address.
pub type NodeId = [u8; 6];

// ---------------------------------------------------------------------------
// Drive
// ---------------------------------------------------------------------------

/// Velocity command sent to motor nodes.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct DriveCmd {
    /// Linear velocity in m/s. Positive = forward.
    pub linear_vel: f32,
    /// Angular velocity in rad/s. Positive = counter-clockwise.
    pub angular_vel: f32,
}

/// Per-motor telemetry published by each motor node.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct DriveStatus {
    pub node_id: NodeId,
    /// Electrical RPM.
    pub rpm: f32,
    /// Phase current in amps (q-axis).
    pub current_q: f32,
    /// Bus voltage in volts.
    pub voltage: f32,
    /// Board temperature in °C.
    pub temperature: f32,
    /// Fault flags (0 = no fault).
    pub fault: u16,
}

/// Emergency stop. Any node can publish, all motor nodes must obey.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct EStop {
    pub source: NodeId,
    pub reason: EStopReason,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[repr(u8)]
pub enum EStopReason {
    Manual = 0,
    HeartbeatTimeout = 1,
    Overcurrent = 2,
    Thermal = 3,
}

// ---------------------------------------------------------------------------
// Tool
// ---------------------------------------------------------------------------

/// Generic tool command. Payload is role-specific.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCmd {
    pub action: alloc::string::String,
    /// Role-specific parameters (postcard-encoded inner payload).
    #[serde(with = "serde_bytes")]
    pub params: alloc::vec::Vec<u8>,
}

/// Generic tool status.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolStatus {
    pub node_id: NodeId,
    pub busy: bool,
    pub error: u16,
    #[serde(with = "serde_bytes")]
    pub data: alloc::vec::Vec<u8>,
}

// ---------------------------------------------------------------------------
// System: heartbeat, discovery, assignment
// ---------------------------------------------------------------------------

/// Published by every node at 10 Hz.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Heartbeat {
    pub node_id: NodeId,
    pub status: NodeStatus,
    pub error_code: u16,
    /// CPU load 0–100%.
    pub cpu_load: u8,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[repr(u8)]
pub enum NodeStatus {
    Idle = 0,
    Running = 1,
    Error = 2,
    Updating = 3,
}

/// Node discovery announcement. Published at boot and every 5s.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Announce {
    pub node_id: NodeId,
    pub name: Option<alloc::string::String>,
    pub role: Option<alloc::string::String>,
    /// Firmware version packed as (major << 16 | minor << 8 | patch).
    pub fw_version: u32,
    /// Hardware capability bitfield.
    pub capabilities: Capabilities,
    pub uptime_s: u32,
}

/// Hardware capabilities detected at boot.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Capabilities(pub u32);

impl Capabilities {
    pub const MOTOR: u32 = 1 << 0;
    pub const HALL_SENSORS: u32 = 1 << 1;
    pub const ENCODER: u32 = 1 << 2;
    pub const STEPPER: u32 = 1 << 3;
    pub const ADC: u32 = 1 << 4;
    pub const WS2812: u32 = 1 << 5;
    pub const PWM: u32 = 1 << 6;
    pub const GPIO: u32 = 1 << 7;
    pub const IMU: u32 = 1 << 8;
    pub const CAN: u32 = 1 << 9;

    pub fn has(self, flag: u32) -> bool {
        self.0 & flag != 0
    }
}

/// Role assignment from brain to node.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoleAssignment {
    pub target: NodeId,
    pub role: alloc::string::String,
    pub name: alloc::string::String,
    /// Role-specific configuration (postcard-encoded).
    #[serde(with = "serde_bytes")]
    pub config: alloc::vec::Vec<u8>,
}

/// Time sync beacon from brain.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct TimeSync {
    /// Brain's current time in microseconds since epoch.
    pub timestamp_us: u64,
    /// Beacon sequence number for round-trip measurement.
    pub seq: u32,
}

mod serde_bytes {
    use alloc::vec::Vec;
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &Vec<u8>, s: S) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(bytes.as_slice(), s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        serde::Deserialize::deserialize(d)
    }
}
