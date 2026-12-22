//! torc A2.7 board constants and ADC scaling.
//!
//! Sources, for every number below:
//! - NET: netlist of `hardware/A27/torc-a27.vcad` (branch `hardware/torc-a27`,
//!   commit ad66158), with the A27c pin map from `hardware/source/torc_a27c.rs`.
//! - DRV: TI DRV8353 datasheet SLVSDY6A.
//! - ENC: MagnTek MT6835 datasheet rev 1.3.
//! - BOM: `hardware/A27/torc-a27-bom-lcsc.csv`.
//! - SIM: `hardware/A27/SIMULATION-REPORT.md`.

/// PWM and control rate [Hz]. SIM pass 6 rates the board at 24 kHz.
pub const PWM_HZ: f32 = 24_000.0;
/// Control period [s].
pub const DT: f32 = 1.0 / PWM_HZ;

/// ADC full scale [counts]: 12-bit.
pub const ADC_COUNTS: f32 = 4096.0;
/// ADC and current amplifier reference [V]. NET: MCU VREF+ and DRV8353 VREF are
/// both on V3, so current readings do not depend on its exact value.
pub const V_REF: f32 = 3.3;

/// Phase shunts R20-R22 [ohm]. BOM: 2 mΩ 1 %.
pub const SHUNT_OHMS: f32 = 0.002;
/// Current amplifier gain [V/V]. DRV table 7.5 offers 5, 10, 20 and 40.
/// 10 is the highest that covers the board's 57 A peak (40 A RMS) rating.
pub const CSA_GAIN: f32 = 10.0;
/// The amplifier is linear from 0.25 V to VREF - 0.25 V (DRV table 7.5).
pub const CSA_HEADROOM_V: f32 = 0.25;
/// Phase current per ADC count [A].
pub const AMPS_PER_COUNT: f32 = V_REF / ADC_COUNTS / (CSA_GAIN * SHUNT_OHMS);
/// Largest current the amplifier reports linearly [A]: 70 A.
pub const CURRENT_FULL_SCALE: f32 = (V_REF / 2.0 - CSA_HEADROOM_V) / (CSA_GAIN * SHUNT_OHMS);
/// Reading at zero current: VREF/2 in bidirectional mode (DRV 8.3.4.1).
pub const CURRENT_ZERO_COUNTS: f32 = ADC_COUNTS / 2.0;
/// Largest believable zero offset [counts]. DRV: ±3 mV input offset x 10 is
/// 37 counts; drift and the VREF/2 divider get the rest.
pub const CURRENT_OFFSET_MAX: f32 = 80.0;

/// Bus divider ratio. NET: R6 + R7 = 240 kΩ over R8 = 10 kΩ, from VM.
pub const BUS_DIVIDER: f32 = 25.0;
/// Bus voltage per ADC count [V].
pub const BUS_VOLTS_PER_COUNT: f32 = V_REF * BUS_DIVIDER / ADC_COUNTS;

/// Worst error of a bus reading near 55 V [V]: dividers 0.58 %, the 3.3 V
/// regulator 1.5 % (TLV757P) and an assumed 0.65 % for the ADC.
pub const BUS_ERROR: f32 = 1.5;
/// The bus clamp may start to conduct here at 25 °C [V]. PROPOSED for A27c.
pub const BUS_CLAMP: f32 = 60.0;

/// NTC pull-up R9 [ohm]. NET: R9 to V3, R10 (NTC) to ground.
pub const NTC_PULLUP: f32 = 10_000.0;
/// NTC R10 at 25 °C [ohm]. BOM: Murata NCP18XH103F03RB.
pub const NTC_R25: f32 = 10_000.0;
/// NTC beta, 25/85 °C [K]. BOM.
pub const NTC_BETA: f32 = 3434.0;
/// Outside these counts the NTC is open or shorted (about -45 and +160 °C).
pub const NTC_COUNTS: (f32, f32) = (90.0, 3960.0);

/// Brake resistors R30A-C, equal and in parallel. NET. The bank's figures below
/// all follow from this count.
pub const BRAKE_RESISTORS: f32 = 3.0;
/// Brake bank resistance [ohm]. BOM: 220 Ω each.
pub const BRAKE_OHMS: f32 = 220.0 / BRAKE_RESISTORS;
/// Brake bank continuous power [W]. BOM: 2 W each, and at most 14 % long-run
/// duty at 55 V, which is 1.925 W each.
pub const BRAKE_WATTS: f32 = 1.92 * BRAKE_RESISTORS;
/// Brake bank pulse energy budget [J]. BOM note: at most 0.5 s full on and 7 J
/// per resistor. 5.8 J is just under 0.5 s at 55 V.
pub const BRAKE_JOULES: f32 = 5.8 * BRAKE_RESISTORS;

/// Encoder resolution [bits]. ENC section 7.6.8.
pub const ENCODER_BITS: u32 = 21;
/// Encoder output delay at constant speed [s]. ENC table 5: 10 µs typical.
pub const ENCODER_DELAY: f32 = 10e-6;

/// Dead time the timer inserts between the two gates of a leg [s]. The driver
/// also waits for each gate to discharge, then adds its own 100 ns. Estimate:
/// 72 nC (BSC040N10NS5 maximum gate charge) at 200 mA is 0.36 µs.
pub const DEAD_TIME: f32 = 500e-9;

/// Shortest low-side on-command that still gives a valid current sample at its
/// middle [s]. Half of it must cover, in order (estimates, to be checked on a
/// bench): [`DEAD_TIME`], 0.3 µs of gate rise at 100 mA, 0.5 µs of amplifier
/// settling (DRV table 7.5, gain 10) and 0.2 µs of sampling.
pub const MIN_LOW_SIDE_TIME: f32 = 2.0 * 1.5e-6;
/// The same limit as a duty.
pub const MAX_SAMPLED_DUTY: f32 = 1.0 - MIN_LOW_SIDE_TIME * PWM_HZ;

/// DRV8353S register values, written before the bridge may turn on.
///
/// The power-on defaults are not safe here: 1 A / 2 A gate drive (SIM pass 3
/// allows at most 150 mA / 300 mA) and overcurrent that retries by itself.
pub mod driver_registers {
    /// All three legs shut down on overcurrent (OCP_ACT); 6x PWM mode; gate
    /// drive and supply faults enabled.
    pub const DRIVER_CONTROL: (u8, u16) = (0x02, 1 << 10);
    /// High side 100 mA source, 200 mA sink. The LOCK field reads 011b unlocked.
    pub const GATE_DRIVE_HS: (u8, u16) = (0x03, 0b011 << 8 | 0b0010 << 4 | 0b0010);
    /// Low side the same; TDRIVE 2 µs (72 nC at 100 mA takes 0.72 µs).
    pub const GATE_DRIVE_LS: (u8, u16) = (0x04, 0b10 << 8 | 0b0010 << 4 | 0b0010);
    /// Dead time 100 ns, overcurrent latched (OCP_MODE = 00b), 2 µs deglitch, VDS trip 0.6 V.
    /// That is about 150 A through a cold 4 mΩ FET: short-circuit protection only.
    pub const OCP_CONTROL: (u8, u16) = (0x05, 0b01 << 8 | 0b01 << 4 | 0b1001);
    /// Zero at VREF/2, gain 10, sense trip 0.25 V (SEN_LVL = 00b), 125 A through the shunt.
    pub const CSA_CONTROL: (u8, u16) = (0x06, 1 << 9 | 0b01 << 6);

    /// In writing order.
    pub const ALL: [(u8, u16); 5] =
        [DRIVER_CONTROL, GATE_DRIVE_HS, GATE_DRIVE_LS, OCP_CONTROL, CSA_CONTROL];
}

/// Phase current [A, into the motor] from ADC counts and the calibrated zero.
///
/// DRV eq. 3 gives the current from SP to SN as (VREF/2 - SO) / (G·R). That is
/// low-side current to ground, i.e. out of the motor, so into the motor is the
/// negative of it.
#[inline]
pub fn current(counts: u16, zero: f32) -> f32 {
    (counts as f32 - zero) * AMPS_PER_COUNT
}

/// True when a reading is outside the amplifier's linear range.
#[inline]
pub fn current_saturated(counts: u16) -> bool {
    let margin = CSA_HEADROOM_V / V_REF * ADC_COUNTS;
    (counts as f32) < margin || counts as f32 > ADC_COUNTS - margin
}

/// Bus voltage [V] from ADC counts.
#[inline]
pub fn bus_voltage(counts: u16) -> f32 {
    counts as f32 * BUS_VOLTS_PER_COUNT
}

/// Board temperature [°C] from (filtered) ADC counts. `None` if the sensor
/// reads open or shorted.
pub fn temperature(counts: f32) -> Option<f32> {
    if !(NTC_COUNTS.0..=NTC_COUNTS.1).contains(&counts) {
        return None;
    }
    let ohms = NTC_PULLUP * counts / (ADC_COUNTS - counts);
    let inv_t = 1.0 / 298.15 + libm::logf(ohms / NTC_R25) / NTC_BETA;
    Some(1.0 / inv_t - 273.15)
}

/// The inverse conversions, for simulators and tests.
pub mod counts {
    use super::*;

    fn adc(x: f32) -> u16 {
        (x + 0.5).clamp(0.0, ADC_COUNTS - 1.0) as u16
    }

    /// Counts for a phase current [A, into the motor], clipped like the ADC.
    pub fn current(amps: f32) -> u16 {
        adc(CURRENT_ZERO_COUNTS + amps / AMPS_PER_COUNT)
    }

    /// Counts for a bus voltage [V].
    pub fn bus_voltage(volts: f32) -> u16 {
        adc(volts / BUS_VOLTS_PER_COUNT)
    }

    /// Counts for a board temperature [°C].
    pub fn temperature(celsius: f32) -> u16 {
        let ohms = NTC_R25 * libm::expf(NTC_BETA * (1.0 / (celsius + 273.15) - 1.0 / 298.15));
        adc(ADC_COUNTS * ohms / (ohms + NTC_PULLUP))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_round_trips() {
        for amps in [-65.0, -1.0, 0.0, 12.5, 65.0] {
            let i = current(counts::current(amps), CURRENT_ZERO_COUNTS);
            assert!((i - amps).abs() <= AMPS_PER_COUNT, "{amps} -> {i}");
        }
        for volts in [10.0, 48.0, 60.0] {
            assert!((bus_voltage(counts::bus_voltage(volts)) - volts).abs() <= BUS_VOLTS_PER_COUNT);
        }
        for t in [-20.0, 25.0, 85.0, 110.0] {
            let back = temperature(counts::temperature(t) as f32).unwrap();
            assert!((back - t).abs() < 0.5, "{t} -> {back}");
        }
    }

    #[test]
    fn documented_values() {
        // SIMULATION-REPORT.md pass 4: 48 V reads 1.92 V.
        assert_eq!(counts::bus_voltage(48.0), (1.92 / 3.3 * 4096.0f32 + 0.5) as u16);
        assert!((CURRENT_FULL_SCALE - 70.0).abs() < 1e-3);
        assert!(!current_saturated(counts::current(69.0)));
        assert!(current_saturated(counts::current(71.0)));
        assert!(current_saturated(counts::current(-71.0)));
    }

    #[test]
    fn broken_ntc_is_detected() {
        assert_eq!(temperature(0.0), None);
        assert_eq!(temperature(4095.0), None);
    }
}
