//! Fleet manifest and role assignment engine.

use std::collections::HashMap;
use torc_protocol::NodeId;

/// Expected fleet topology. The brain uses this to assign roles to nodes
/// as they appear on the network.
pub struct Manifest {
    pub nodes: Vec<NodeSpec>,
}

impl Manifest {
    pub fn new(nodes: Vec<NodeSpec>) -> Self {
        Self { nodes }
    }

    /// Find an unassigned spec that matches the given capabilities.
    pub fn match_node(&self, capabilities: u32, assigned: &HashMap<String, NodeId>) -> Option<&NodeSpec> {
        self.nodes.iter().find(|spec| {
            !assigned.contains_key(&spec.name) && spec.role.required_capabilities() & capabilities == spec.role.required_capabilities()
        })
    }
}

/// Expected node in the fleet.
pub struct NodeSpec {
    /// PoE switch port (for port-based identity).
    pub port: u8,
    /// Role to assign.
    pub role: Role,
    /// Human name (e.g., "motor-fl").
    pub name: String,
    /// Role-specific config bytes.
    pub config: Vec<u8>,
}

impl NodeSpec {
    pub fn new(port: u8, role: Role, name: &str) -> Self {
        Self {
            port,
            role,
            name: name.to_string(),
            config: Vec::new(),
        }
    }

    pub fn with_config(mut self, config: Vec<u8>) -> Self {
        self.config = config;
        self
    }
}

/// Node role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Motor,
    Stepper,
    Lights,
    Sensor,
    Valve,
    Bridge,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Motor => "motor",
            Self::Stepper => "stepper",
            Self::Lights => "lights",
            Self::Sensor => "sensor",
            Self::Valve => "valve",
            Self::Bridge => "bridge",
        }
    }

    /// Capabilities required for this role.
    pub fn required_capabilities(self) -> u32 {
        use torc_protocol::Capabilities;
        match self {
            Self::Motor => Capabilities::MOTOR | Capabilities::HALL_SENSORS,
            Self::Stepper => Capabilities::STEPPER,
            Self::Lights => Capabilities::WS2812,
            Self::Sensor => Capabilities::ADC,
            Self::Valve => Capabilities::GPIO,
            Self::Bridge => Capabilities::CAN,
        }
    }
}

/// Active fleet state. Tracks which nodes are online and assigned.
pub struct Fleet {
    pub manifest: Manifest,
    pub assigned: HashMap<String, NodeId>,
}

impl Fleet {
    pub fn new(manifest: Manifest) -> Self {
        Self {
            manifest,
            assigned: HashMap::new(),
        }
    }

    /// Try to assign a newly discovered node.
    pub fn try_assign(&mut self, node_id: NodeId, capabilities: u32) -> Option<&NodeSpec> {
        if let Some(spec) = self.manifest.match_node(capabilities, &self.assigned) {
            let name = spec.name.clone();
            self.assigned.insert(name, node_id);
            Some(spec)
        } else {
            None
        }
    }
}
