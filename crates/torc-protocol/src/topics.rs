/// Numeric topic identifier. Packed into the frame header.
pub type TopicId = u16;

/// Well-known topics in the TORC protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    // Application topics (0x0001–0x00EF)
    DriveCmd,
    DriveStatus,
    DriveEstop,
    ToolCmd,
    ToolStatus,
    SensorImu,
    SensorAdc,
    PowerStatus,

    // System topics (0x00F0–0x00FF)
    Heartbeat,
    TimeSync,
    Announce,
    Assign,
    Ota,
}

impl Topic {
    pub const fn id(self) -> TopicId {
        match self {
            Self::DriveCmd => 0x0001,
            Self::DriveStatus => 0x0002,
            Self::DriveEstop => 0x0003,
            Self::ToolCmd => 0x0010,
            Self::ToolStatus => 0x0011,
            Self::SensorImu => 0x0020,
            Self::SensorAdc => 0x0021,
            Self::PowerStatus => 0x0030,
            Self::Heartbeat => 0x00F0,
            Self::TimeSync => 0x00F1,
            Self::Announce => 0x00F2,
            Self::Assign => 0x00F3,
            Self::Ota => 0x00F4,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::DriveCmd => "/drive/cmd",
            Self::DriveStatus => "/drive/status",
            Self::DriveEstop => "/drive/estop",
            Self::ToolCmd => "/tool/cmd",
            Self::ToolStatus => "/tool/status",
            Self::SensorImu => "/sensor/imu",
            Self::SensorAdc => "/sensor/adc",
            Self::PowerStatus => "/power/status",
            Self::Heartbeat => "/torc/heartbeat",
            Self::TimeSync => "/torc/time",
            Self::Announce => "/torc/announce",
            Self::Assign => "/torc/assign",
            Self::Ota => "/torc/ota",
        }
    }

    /// UDP port for this topic's multicast group.
    pub const fn port(self) -> u16 {
        4900 + (self.id() & 0x00FF) as u16
    }

    /// Multicast group address: 239.42.{hi}.{lo}
    pub const fn multicast_addr(self) -> [u8; 4] {
        let id = self.id();
        [239, 42, (id >> 8) as u8, id as u8]
    }

    pub fn from_id(id: TopicId) -> Option<Self> {
        match id {
            0x0001 => Some(Self::DriveCmd),
            0x0002 => Some(Self::DriveStatus),
            0x0003 => Some(Self::DriveEstop),
            0x0010 => Some(Self::ToolCmd),
            0x0011 => Some(Self::ToolStatus),
            0x0020 => Some(Self::SensorImu),
            0x0021 => Some(Self::SensorAdc),
            0x0030 => Some(Self::PowerStatus),
            0x00F0 => Some(Self::Heartbeat),
            0x00F1 => Some(Self::TimeSync),
            0x00F2 => Some(Self::Announce),
            0x00F3 => Some(Self::Assign),
            0x00F4 => Some(Self::Ota),
            _ => None,
        }
    }
}
