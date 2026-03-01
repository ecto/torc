//! PoE switch power management.
//!
//! Controls per-port power via the PoE switch's management interface.
//! Supports SNMP (industrial switches) and vendor-specific APIs (Netonix).

/// Per-port power state.
#[derive(Debug, Clone)]
pub struct PortStatus {
    pub port: u8,
    pub enabled: bool,
    pub voltage: f32,
    pub current: f32,
    pub power_w: f32,
    pub device_name: Option<String>,
}

/// Trait for PoE switch management. Implement per-vendor.
pub trait PoeSwitch: Send {
    /// Query all port statuses.
    fn port_status(&self) -> Vec<PortStatus>;

    /// Enable or disable PoE on a specific port.
    fn set_port_power(&mut self, port: u8, enabled: bool) -> Result<(), String>;

    /// Power cycle a port (disable, wait, enable).
    fn power_cycle(&mut self, port: u8) -> Result<(), String> {
        self.set_port_power(port, false)?;
        std::thread::sleep(std::time::Duration::from_secs(2));
        self.set_port_power(port, true)
    }
}
