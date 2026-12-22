//! DRV8353S configuration over SPI (TI SLVSDY6A, sections 8.5 and 8.6).

use torc_control::a27::{driver_registers as reg, PWM_HZ};

const READ: u16 = 1 << 15;
const DATA: u16 = 0x7FF;
/// CLR_FLT in the driver control register.
const CLEAR_FAULTS: u16 = 1;
/// The LOCK field of register 0x03: 110b ignores later writes.
const LOCK: u16 = 0b110 << 8;
const LOCK_MASK: u16 = 0b111 << 8;

/// From ENABLE to the first frame [ticks]: 2 ms. The datasheet needs 1 ms.
const WAKE_TICKS: u32 = (0.002 * PWM_HZ) as u32;

const fn write(register: (u8, u16)) -> u16 {
    (register.0 as u16) << 11 | register.1
}

const fn read(address: u8) -> u16 {
    READ | (address as u16) << 11
}

/// Writes the configuration, reads it back, and only then reports ready.
///
/// Call [`Configurator::step`] once per tick. One frame goes out per tick; its
/// reply is passed to the next call.
#[derive(Debug, Clone, Default)]
pub struct Configurator {
    tick: u32,
    /// Ticks in a row with nFAULT high.
    healthy: u32,
    ready: bool,
}

/// nFAULT must be high this long. The timer break also latches it, and the
/// latch from the wake-up has to be cleared while the line is already high.
const HEALTHY_TICKS: u32 = 4;

const WRITES: u32 = reg::ALL.len() as u32;
/// Frame indices: clear faults, write all, read all, lock.
const FIRST_READ: u32 = 1 + WRITES;
const LOCK_FRAME: u32 = FIRST_READ + WRITES;
const DONE: u32 = LOCK_FRAME + 1;

impl Configurator {
    /// `enabled` is the ENABLE pin, `healthy` is nFAULT high, `reply` answers
    /// the frame returned by the previous call. Returns the next frame to send.
    pub fn step(&mut self, enabled: bool, healthy: bool, reply: Option<u16>) -> Option<u16> {
        // Disabling the driver erases its registers.
        if !enabled {
            *self = Self::default();
            return None;
        }
        if self.ready {
            return None;
        }
        self.tick += 1;
        self.healthy = if healthy { self.healthy + 1 } else { 0 };
        let frame = self.tick.checked_sub(WAKE_TICKS)?;

        // The previous frame was a read: its answer must be what was written.
        if (FIRST_READ + 1..=LOCK_FRAME).contains(&frame) {
            let (_, expected) = reg::ALL[(frame - FIRST_READ - 1) as usize];
            if reply.map(|r| r & DATA) != Some(expected) {
                *self = Self::default();
                return None;
            }
        }
        match frame {
            0 => Some(write((reg::DRIVER_CONTROL.0, reg::DRIVER_CONTROL.1 | CLEAR_FAULTS))),
            f if f < FIRST_READ => Some(write(reg::ALL[(f - 1) as usize])),
            f if f < LOCK_FRAME => Some(read(reg::ALL[(f - FIRST_READ) as usize].0)),
            LOCK_FRAME => {
                let (address, value) = reg::GATE_DRIVE_HS;
                Some(write((address, value & !LOCK_MASK | LOCK)))
            }
            _ => {
                if self.healthy >= HEALTHY_TICKS {
                    self.ready = true;
                } else if frame > DONE + WAKE_TICKS {
                    // Still faulty 2 ms later: start over.
                    *self = Self::default();
                }
                None
            }
        }
    }

    /// Configured, verified, and enabled ever since.
    pub fn ready(&self) -> bool {
        self.ready
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    /// Register-level model of the driver. `stuck` cannot be written.
    #[derive(Default)]
    struct Chip {
        registers: [u16; 8],
        stuck: Option<u8>,
        writes: std::vec::Vec<(u8, u16)>,
    }

    impl Chip {
        fn frame(&mut self, frame: u16) -> u16 {
            let address = (frame >> 11 & 0xF) as u8;
            let old = self.registers[address as usize];
            if frame & READ == 0 {
                self.writes.push((address, frame & DATA));
                if self.stuck != Some(address) {
                    // CLR_FLT reads back as zero.
                    let clear = if address == 2 { CLEAR_FAULTS } else { 0 };
                    self.registers[address as usize] = frame & DATA & !clear;
                }
            }
            // The top five reply bits are "don't care".
            old | 0xF800
        }
    }

    fn run(chip: &mut Chip, configurator: &mut Configurator, healthy: bool, ticks: u32) -> u32 {
        let mut reply = None;
        for tick in 0..ticks {
            if configurator.ready() {
                return tick;
            }
            reply = configurator.step(true, healthy, reply).map(|f| chip.frame(f));
        }
        ticks
    }

    #[test]
    #[allow(clippy::unusual_byte_groupings)] // grouped like the datasheet
    fn frames_match_the_datasheet_layout() {
        // W0, four address bits, eleven data bits.
        assert_eq!(write((0x05, 0x119)), 0b0_0101_001_0001_1001);
        assert_eq!(read(0x03), 0b1_0011_000_0000_0000);
    }

    #[test]
    fn waits_writes_verifies_and_locks() {
        let (mut chip, mut c) = (Chip::default(), Configurator::default());
        for _ in 0..WAKE_TICKS - 1 {
            assert_eq!(c.step(true, true, None), None);
        }
        let mut c = Configurator::default();
        let ticks = run(&mut chip, &mut c, true, 1000);
        assert!(c.ready());
        assert!(ticks < 100, "{ticks}");
        assert_eq!(chip.writes[1..6], reg::ALL);
        assert_eq!(*chip.writes.last().unwrap(), (0x03, 0x622));
    }

    #[test]
    fn never_ready_with_a_wrong_readback_or_a_dead_bus() {
        for (address, _) in reg::ALL {
            let mut chip = Chip { stuck: Some(address), ..Default::default() };
            let mut c = Configurator::default();
            run(&mut chip, &mut c, true, 5000);
            assert!(!c.ready(), "register {address}");
        }
        for dead in [0, 0xFFFF] {
            let mut c = Configurator::default();
            for _ in 0..5000 {
                c.step(true, true, Some(dead));
                assert!(!c.ready());
            }
        }
    }

    #[test]
    fn a_held_fault_line_blocks_ready_and_disable_forgets() {
        let (mut chip, mut c) = (Chip::default(), Configurator::default());
        run(&mut chip, &mut c, false, 5000);
        assert!(!c.ready());
        run(&mut chip, &mut c, true, 1000);
        assert!(c.ready());
        c.step(false, true, None);
        assert!(!c.ready());
    }

    #[test]
    fn ready_waits_until_the_fault_line_has_been_high_a_while() {
        let (mut chip, mut c) = (Chip::default(), Configurator::default());
        let mut reply = None;
        // Low until the configuration is complete, then high.
        for _ in 0..WAKE_TICKS + DONE {
            reply = c.step(true, false, reply).map(|f| chip.frame(f));
        }
        for _ in 1..HEALTHY_TICKS {
            c.step(true, true, None);
            assert!(!c.ready());
        }
        c.step(true, true, None);
        assert!(c.ready());
    }
}
