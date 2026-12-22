#![cfg_attr(target_os = "none", no_std, no_main)]

/// The firmware only exists on the chip; this keeps `cargo test` working.
#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod chip {
    use cortex_m_rt::{entry, exception, ExceptionFrame};
    use torc_a27_firmware::{clock::CORE_HZ, hw, settings};
    use torc_control::Drive;

    #[entry]
    fn main() -> ! {
        let mut core = cortex_m::Peripherals::take().unwrap();
        hw::load_fast_code();
        hw::pins();
        let external_clock = hw::clocks();
        hw::start_cycle_counter(&mut core);
        hw::led_timer();
        hw::led(hw::Led::Fault);
        let reset = hw::reset_cause();

        // Wrong option bytes: CAN traffic during a reset could start the ROM
        // bootloader. Refuse to run, and blink fast.
        if !hw::boots_from_flash() {
            blink(23);
        }

        let drive = settings::config(&hw::record(), hw::chip_id())
            .ok()
            .and_then(|config| Drive::new(config, reset).ok());
        let Some(mut drive) = drive else {
            // No usable motor data for this board.
            blink(26);
        };
        if hw::was_locked_out() {
            drive.lock_out();
        }
        hw::run(drive, external_clock, core)
    }

    /// Blink for ever, with the bridge timer never started and ENABLE low.
    /// `bit` of the cycle counter sets the speed.
    fn blink(bit: u32) -> ! {
        loop {
            cortex_m::asm::delay(CORE_HZ / 100);
            hw::led(if hw::cycles() >> bit & 1 == 0 { hw::Led::Fault } else { hw::Led::Off });
        }
    }

    /// Turn everything off and wait for the watchdog to reset the chip.
    fn stop() -> ! {
        hw::all_off();
        loop {
            cortex_m::asm::nop();
        }
    }

    #[panic_handler]
    fn panic(_: &core::panic::PanicInfo) -> ! {
        stop()
    }

    #[exception]
    unsafe fn HardFault(_: &ExceptionFrame) -> ! {
        stop()
    }

    /// The external clock died. The timer break has already turned the bridge
    /// off, and CAN would now be out of tolerance.
    #[exception]
    unsafe fn NonMaskableInt() {
        stop()
    }

    #[exception]
    unsafe fn DefaultHandler(_: i16) {
        stop()
    }
}
