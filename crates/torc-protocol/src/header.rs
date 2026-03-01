use serde::{Deserialize, Serialize};

/// Flags byte in the frame header.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Flags(pub u8);

impl Flags {
    pub const COMPRESSED: u8 = 0b0000_0001;
    pub const RELIABLE: u8 = 0b0000_0010;
    pub const AUTHENTICATED: u8 = 0b0000_0100;

    pub fn compressed(self) -> bool {
        self.0 & Self::COMPRESSED != 0
    }

    pub fn reliable(self) -> bool {
        self.0 & Self::RELIABLE != 0
    }

    pub fn authenticated(self) -> bool {
        self.0 & Self::AUTHENTICATED != 0
    }
}

/// 16-byte frame header. Precedes every TORC UDP datagram.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct FrameHeader {
    pub magic: u8,
    pub flags: Flags,
    pub topic_id: u16,
    pub sequence: u32,
    pub timestamp_us: u64,
}

impl FrameHeader {
    pub const SIZE: usize = 16;

    pub fn new(topic_id: u16, sequence: u32, timestamp_us: u64) -> Self {
        Self {
            magic: crate::MAGIC,
            flags: Flags::default(),
            topic_id,
            sequence,
            timestamp_us,
        }
    }

    /// Encode header to bytes (big-endian).
    pub fn encode(&self, buf: &mut [u8; Self::SIZE]) {
        buf[0] = self.magic;
        buf[1] = self.flags.0;
        buf[2..4].copy_from_slice(&self.topic_id.to_be_bytes());
        buf[4..8].copy_from_slice(&self.sequence.to_be_bytes());
        buf[8..16].copy_from_slice(&self.timestamp_us.to_be_bytes());
    }

    /// Decode header from bytes (big-endian).
    pub fn decode(buf: &[u8; Self::SIZE]) -> Option<Self> {
        if buf[0] != crate::MAGIC {
            return None;
        }
        Some(Self {
            magic: buf[0],
            flags: Flags(buf[1]),
            topic_id: u16::from_be_bytes([buf[2], buf[3]]),
            sequence: u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]),
            timestamp_us: u64::from_be_bytes([
                buf[8], buf[9], buf[10], buf[11], buf[12], buf[13], buf[14], buf[15],
            ]),
        })
    }
}

/// A complete TORC frame: header + payload bytes.
pub struct Frame<'a> {
    pub header: FrameHeader,
    pub payload: &'a [u8],
}

impl<'a> Frame<'a> {
    /// Decode a frame from a UDP datagram.
    pub fn from_bytes(buf: &'a [u8]) -> Option<Self> {
        if buf.len() < FrameHeader::SIZE {
            return None;
        }
        let header = FrameHeader::decode(buf[..FrameHeader::SIZE].try_into().ok()?)?;
        Some(Self {
            header,
            payload: &buf[FrameHeader::SIZE..],
        })
    }
}
