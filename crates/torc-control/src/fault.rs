//! Fault codes and the latched fault set.

/// Reasons the bridge was turned off. The value is the bit in [`Faults`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Fault {
    /// The timer break input tripped: gate driver fault or current comparator.
    HardwareBreak = 0,
    /// The gate driver reports a fault, or lost its configuration.
    GateDriver = 1,
    /// A measured phase current was over the trip level or out of range.
    OverCurrent = 2,
    OverVoltage = 3,
    UnderVoltage = 4,
    OverTemperature = 5,
    /// The board temperature sensor reads open or shorted.
    TemperatureSensor = 6,
    /// Too many bad encoder readings in a row.
    EncoderLost = 7,
    /// The current amplifiers' zero readings are not believable.
    CurrentOffset = 8,
    /// No new command within the timeout while running.
    CommandTimeout = 9,
    /// The command or the control math produced a non-finite number.
    BadNumber = 10,
    /// The control interrupt missed its deadline.
    Overrun = 11,
    /// The last reset came from the watchdog.
    Watchdog = 12,
    /// The clock the board was built for is missing or stopped.
    Clock = 13,
    /// The bus and the battery side disagree: the input FETs are not on.
    InputOpen = 14,
    /// Too many faults in a row stopped a running bridge. Only power-off clears it.
    LockedOut = 15,
    /// The motor turned faster than its limit.
    OverSpeed = 16,
    /// The motor's voltage does not fit the measured angle: encoder offset or
    /// direction wrong, phases swapped, or the reading is stuck.
    WrongAngle = 17,
}

/// A set of faults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Faults(pub u32);

impl Faults {
    pub const NONE: Faults = Faults(0);

    pub fn insert(&mut self, fault: Fault) {
        self.0 |= 1 << fault as u8;
    }

    pub fn contains(self, fault: Fault) -> bool {
        self.0 & (1 << fault as u8) != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}
