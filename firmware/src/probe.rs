//! Hardware auto-detection at boot.
//!
//! Probes GPIOs, ADC, I2C to determine what's physically connected to this
//! board. Returns a capability bitfield that the brain uses for role matching.

use torc_protocol::Capabilities;

/// Detect connected hardware and return capability flags.
pub fn detect_hardware() -> Capabilities {
    let mut caps = Capabilities(0);

    // Check for DRV8301 gate driver (SPI device on known CS pin)
    if probe_gate_driver() {
        caps.0 |= Capabilities::MOTOR;
    }

    // Check for Hall sensor inputs (3 GPIO pins with pull-ups)
    if probe_hall_sensors() {
        caps.0 |= Capabilities::HALL_SENSORS;
    }

    // Check for encoder inputs (A/B quadrature on known pins)
    if probe_encoder() {
        caps.0 |= Capabilities::ENCODER;
    }

    // Check for TMC stepper driver (UART or SPI on known pins)
    if probe_stepper_driver() {
        caps.0 |= Capabilities::STEPPER;
    }

    // ADC channels are always present on ESP32
    caps.0 |= Capabilities::ADC;

    // GPIO is always present
    caps.0 |= Capabilities::GPIO;

    // Check for WS2812 data line (pull-up on known pin)
    if probe_ws2812() {
        caps.0 |= Capabilities::WS2812;
    }

    // Check for CAN transceiver (TWAI peripheral responds)
    if probe_can() {
        caps.0 |= Capabilities::CAN;
    }

    caps
}

// --- Probe functions (stubs — real impl reads GPIO/SPI/I2C on ESP32) ---

fn probe_gate_driver() -> bool {
    // TODO: SPI transaction to DRV8301 status register
    false
}

fn probe_hall_sensors() -> bool {
    // TODO: Read 3 hall GPIO pins, check for valid state (not 0b000 or 0b111)
    false
}

fn probe_encoder() -> bool {
    // TODO: Check for quadrature signal on encoder pins
    false
}

fn probe_stepper_driver() -> bool {
    // TODO: UART query to TMC2209 (read IFCNT register)
    false
}

fn probe_ws2812() -> bool {
    // TODO: Check for pull-up on WS2812 data pin
    false
}

fn probe_can() -> bool {
    // TODO: Initialize TWAI in listen-only mode, check for bus activity
    false
}
