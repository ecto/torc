#![cfg_attr(target_os = "none", no_std, no_main)]

/// The firmware only exists on the chip; this keeps `cargo test` working.
#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod chip {
    use cortex_m_rt::{entry, exception, ExceptionFrame};
    use torc_a27_firmware::{hw, settings};
    use torc_control::Drive;

    #[entry]
    fn main() -> ! {
        let mut core = cortex_m::Peripherals::take().unwrap();
        hw::load_fast_code();
        hw::pins();
        let external_clock = hw::clocks();
        hw::start_cycle_counter(&mut core);
        let reset = hw::reset_cause();

        let drive = settings::CONFIG.and_then(|config| Drive::new(config, reset).ok());
        let Some(drive) = drive else {
            // No usable motor configuration: the timer stays off and ENABLE low.
            loop {
                hw::led(hw::cycles() >> 26 & 1 == 0);
            }
        };
        hw::run(drive, external_clock, core)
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
