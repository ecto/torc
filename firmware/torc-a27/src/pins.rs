//! The one place that says which pin does what.
//!
//! PROVISIONAL until A27c is published. Source: `u1_net` in
//! `hardware/source/torc_a27c.rs`, branch `hardware/torc-a27`. `tests/netlist.rs`
//! compares this table with the generated board.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Port {
    A,
    B,
    F,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Analog,
    Input,
    /// Input with the internal pull-up.
    InputPullUp,
    /// Push-pull output and its level at start-up.
    Output(bool),
    /// Alternate function.
    Alternate(u8),
    /// Left as the chip resets it: clock input and debug port.
    Untouched,
}

#[derive(Debug, Clone, Copy)]
pub struct Pin {
    /// LQFP-48 pad.
    pub pad: u8,
    pub port: Port,
    pub number: u8,
    /// Net name on the board.
    pub net: &'static str,
    pub mode: Mode,
}

const fn pin(pad: u8, port: Port, number: u8, net: &'static str, mode: Mode) -> Pin {
    Pin { pad, port, number, net, mode }
}

use Mode::*;
use Port::*;

/// 25 MHz oscillator output into HSE, used in bypass mode.
pub const OSC_IN: Pin = pin(5, F, 0, "OSC_IN", Untouched);
/// Current amplifier outputs, phases U V W: ADC12_IN1 + COMP3, ADC12_IN2 + COMP1,
/// ADC1_IN15 + COMP4.
pub const CURRENT_U: Pin = pin(8, A, 0, "IA", Analog);
pub const CURRENT_V: Pin = pin(9, A, 1, "IB", Analog);
pub const CURRENT_W: Pin = pin(16, B, 0, "IC", Analog);
/// ADC1_IN3.
pub const BATTERY: Pin = pin(10, A, 2, "VBAT_MON", Analog);
/// ADC1_IN4.
pub const TEMPERATURE: Pin = pin(11, A, 3, "TEMP", Analog);
/// ADC2_IN17.
pub const BUS: Pin = pin(12, A, 4, "BUS_MON", Analog);
/// SPI1, shared by the encoder and the gate driver.
pub const SCK: Pin = pin(13, A, 5, "SCK", Alternate(5));
pub const MISO: Pin = pin(14, A, 6, "MISO", Alternate(5));
pub const MOSI: Pin = pin(15, A, 7, "MOSI", Alternate(5));
pub const ENCODER_CS: Pin = pin(17, B, 1, "ENC_CS", Output(true));
pub const DRIVER_CS: Pin = pin(39, A, 15, "DRV_CS", Output(true));
/// Gate driver ENABLE. Low keeps every gate off.
pub const DRIVER_ENABLE: Pin = pin(25, B, 11, "ENABLE", Output(false));
/// Gate driver nFAULT into TIM1_BKIN. The alternate function still lets
/// software read the pin.
pub const DRIVER_FAULT: Pin = pin(26, B, 12, "nFAULT", Alternate(6));
/// TIM1 channels 1 to 3 drive legs W V U: the board crosses them.
pub const GATE_W_LOW: Pin = pin(27, B, 13, "CL", Alternate(6));
pub const GATE_V_LOW: Pin = pin(28, B, 14, "BL", Alternate(6));
pub const GATE_U_LOW: Pin = pin(29, B, 15, "AL", Alternate(4));
pub const GATE_W_HIGH: Pin = pin(30, A, 8, "CH", Alternate(6));
pub const GATE_V_HIGH: Pin = pin(31, A, 9, "BH", Alternate(6));
pub const GATE_U_HIGH: Pin = pin(32, A, 10, "AH", Alternate(6));
/// USB is routed but unused.
pub const USB_DM: Pin = pin(33, A, 11, "USB_DM", Untouched);
pub const USB_DP: Pin = pin(34, A, 12, "USB_DP", Untouched);
pub const SWDIO: Pin = pin(37, A, 13, "SWDIO", Untouched);
pub const SWCLK: Pin = pin(38, A, 14, "SWCLK", Untouched);
/// Brake chopper, TIM4_CH1, high is on. R40 pulls it low while the chip is in
/// reset, so no internal pull-up here.
pub const BRAKE: Pin = pin(43, B, 6, "BRK_O", Alternate(2));
/// Data line of the addressable status LED (D6), TIM3_CH4.
pub const LED: Pin = pin(44, B, 7, "LED", Alternate(10));
/// Also BOOT0: the option bytes nSWBOOT0 = 0, nBOOT0 = 1 must be programmed,
/// or CAN traffic at reset can start the ROM bootloader. Checked at start-up.
pub const CAN_RX: Pin = pin(45, B, 8, "CAN_RX", Alternate(9));
pub const CAN_TX: Pin = pin(46, B, 9, "CAN_TX", Alternate(9));

pub const ALL: [Pin; 28] = [
    OSC_IN, CURRENT_U, CURRENT_V, CURRENT_W, BATTERY, TEMPERATURE, BUS, SCK, MISO, MOSI,
    ENCODER_CS, DRIVER_CS, DRIVER_ENABLE, DRIVER_FAULT, GATE_W_LOW, GATE_V_LOW, GATE_U_LOW,
    GATE_W_HIGH, GATE_V_HIGH, GATE_U_HIGH, SWDIO, SWCLK, BRAKE, LED, CAN_RX, CAN_TX, USB_DM,
    USB_DP,
];

/// TIM1 channel index (0..3) of each phase, U V W.
pub const PHASE_CHANNEL: [usize; 3] = [2, 1, 0];
