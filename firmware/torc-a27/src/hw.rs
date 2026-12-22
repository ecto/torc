//! Everything that touches registers.

use crate::{can, clock, driver::Configurator, encoder, pins, registers as reg, sampling, settings};
use core::cell::{Cell, RefCell};
use cortex_m::interrupt::{free, Mutex};
use cortex_m::peripheral::{DWT, NVIC};
use stm32_metapac::{
    adc::vals::SampleTime, adccommon::vals as adccommon, bdma::vals as dma, can::vals as fdcan, common::Reg, common::RW,
    comp::vals as comp, dac::vals as dac, flash::vals::Latency, gpio::vals as gpio, gpio::Gpio,
    interrupt, iwdg::vals as iwdg, rcc::vals as rcc, spi::regs::Cr1 as SpiCr1, spi::vals as spi,
    timer::vals as tim, Interrupt, ADC1, ADC12_COMMON, ADC2, COMP1, COMP3, COMP4, DAC3, DBGMCU, DMA1, DMAMUX1,
    FDCAN1, FDCANRAM1, FLASH, GPIOA, GPIOB, GPIOF, IWDG, PWR, RCC, SPI1, SYSCFG, TAMP, TIM1, TIM3, TIM4,
};
use torc_control::{
    record::BYTES, Bridge, Command, Drive, EncoderError, Fault, RawInputs, ResetCause, Telemetry,
};

// ---------------------------------------------------------------- shared state

static COMMAND: Mutex<Cell<Command>> =
    Mutex::new(Cell::new(Command { seq: 0, enable: false, clear_faults: false, i_q: 0.0 }));
#[cfg(feature = "bench")]
static FIXED: Mutex<Cell<Option<torc_control::bench::FixedAngle>>> = Mutex::new(Cell::new(None));
#[cfg(feature = "bench")]
static CALIBRATE: Mutex<Cell<Option<crate::calibration::Request>>> = Mutex::new(Cell::new(None));
#[cfg(feature = "bench")]
static PROGRESS: Mutex<Cell<crate::calibration::Progress>> = Mutex::new(Cell::new(crate::calibration::Progress {
    range: None,
    status: None,
    started: false,
    blocked: false,
    voided: None,
}));
#[cfg(feature = "bench")]
static VOIDED: Mutex<Cell<Option<bool>>> = Mutex::new(Cell::new(None));
static REPORT_WANTED: Mutex<Cell<bool>> = Mutex::new(Cell::new(false));
static REPORT: Mutex<Cell<Option<(Telemetry, u32)>>> = Mutex::new(Cell::new(None));
/// PWM periods completed. The watchdog is only fed while this moves.
static TICKS: Mutex<Cell<u32>> = Mutex::new(Cell::new(0));
/// Hands the control state to the interrupt.
static CONTROL: Mutex<RefCell<Option<Control>>> = Mutex::new(RefCell::new(None));

// ---------------------------------------------------------------------- basics

/// Registers that never settle would otherwise hang the start-up with nothing
/// watching. Everything here settles in microseconds.
fn wait(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..1_000_000 {
        if done() {
            return;
        }
    }
    panic!("{}", what)
}

pub fn start_cycle_counter(core: &mut cortex_m::Peripherals) {
    core.DCB.enable_trace();
    core.DWT.enable_cycle_counter();
}

/// Core cycles, wrapping every 27 s.
pub fn cycles() -> u32 {
    DWT::cycle_count()
}

fn port(port: pins::Port) -> Gpio {
    match port {
        pins::Port::A => GPIOA,
        pins::Port::B => GPIOB,
        pins::Port::F => GPIOF,
    }
}

fn set(pin: pins::Pin, high: bool) {
    let shift = if high { 0 } else { 16 };
    port(pin.port).bsrr().write(|w| w.0 = 1 << (pin.number as u32 + shift));
}

fn is_high(pin: pins::Pin) -> bool {
    port(pin.port).idr().read().0 >> pin.number & 1 != 0
}

/// What the status LED shows. It keeps its colour through a reset or a hang, so
/// a healthy firmware blinks and a steady colour never means "running".
#[derive(Clone, Copy)]
pub enum Led {
    Off,
    Healthy,
    Fault,
}

/// Blue, and red plus green: they stay apart even if a part swaps red and green.
/// Dim, because it is a bare LED at arm's length.
static LED_BITS: [reg::LedBits; 3] =
    [reg::led_bits(0, 0, 0), reg::led_bits(0, 0, 24), reg::led_bits(16, 16, 0)];

/// Send a colour. Takes 31 µs in the background, without the CPU, so interrupts
/// cannot stretch a bit. Leave at least 0.3 ms between calls.
pub fn led(show: Led) {
    let bits = &LED_BITS[show as usize];
    let channel = DMA1.ch(0);
    channel.cr().write(|w| w.set_en(false));
    channel.par().write_value(TIM3.ccr(3).as_ptr() as u32);
    channel.mar().write_value(bits.as_ptr() as u32);
    channel.ndtr().write(|w| w.set_ndt(bits.len() as u16));
    channel.cr().write(|w| {
        w.set_dir(dma::Dir::FROM_MEMORY);
        w.set_minc(true);
        w.set_msize(dma::Size::BITS16);
        w.set_psize(dma::Size::BITS16);
        w.set_en(true);
    });
}

/// TIM3 channel 4 makes the LED's pulses. Every period it asks DMA for the next
/// one, and keeps the last, zero, when there are no more.
pub fn led_timer() {
    DMAMUX1.ccr(0).write(|w| w.set_dmareq_id(65)); // TIM3_UP, RM table 93
    TIM3.arr().write(|w| w.set_arr(reg::LED_BIT_CYCLES - 1));
    TIM3.ccmr_output(1).modify(|w| {
        w.set_ocm(1, tim::Ocm::PWM_MODE1);
        w.set_ocpe(1, true);
    });
    TIM3.ccer().modify(|w| w.set_cce(3, true));
    TIM3.dier().write(|w| w.set_ude(true));
    TIM3.cr1().modify(|w| w.set_cen(true));
}

/// Bridge, gate driver, brake and CAN off. Works from any context.
pub fn all_off() {
    TIM1.bdtr().modify(|w| w.set_moe(false));
    set(pins::DRIVER_ENABLE, false);
    TIM4.ccr(0).write(|w| w.set_ccr(0));
    FDCAN1.cccr().modify(|w| w.set_init(true));
}

// --------------------------------------------------------------------- start-up

/// Copy the control code into CCM SRAM (see `memory.x`). Runs before anything
/// that lives there is called.
pub fn load_fast_code() {
    extern "C" {
        static mut __sfast: u32;
        static __efast: u32;
        static __sifast: u32;
    }
    unsafe {
        let start = &raw mut __sfast;
        let words = (&raw const __efast).offset_from(start) as usize;
        for n in 0..words {
            start.add(n).write_volatile((&raw const __sifast).add(n).read_volatile());
        }
    }
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}

/// Marks a locked-out drive in a backup register, which survives every reset but
/// not power-off: the battery pin is on the 3.3 V rail.
const LOCKED_OUT: u32 = 0x10C4_ED0F;

fn remember_lock_out() {
    PWR.cr1().modify(|w| w.set_dbp(true));
    TAMP.bkpr(0).write(|w| w.set_bkp(LOCKED_OUT));
}

pub fn was_locked_out() -> bool {
    RCC.apb1enr1().modify(|w| w.set_rtcapben(true));
    RCC.apb1enr1().read();
    TAMP.bkpr(0).read().bkp() == LOCKED_OUT
}

/// See [`reg::boots_from_flash`].
pub fn boots_from_flash() -> bool {
    reg::boots_from_flash(FLASH.optr().read())
}

/// What is in the flash page for motor and board data, see `memory.x`.
pub fn record() -> [u8; BYTES] {
    extern "C" {
        static _record: [u8; BYTES];
    }
    // SAFETY: `memory.x` puts it in flash, and nothing writes there.
    unsafe { core::ptr::read_volatile(&raw const _record) }
}

/// Make the record in flash void: zeros over its last double word, the only value
/// that may go over something already written (RM0440 5.3.7). Takes up to 83 µs, and
/// everything that reads flash waits. Returns whether it worked.
///
/// If the power fails on the way, the CRC does not fit any more, or the double word
/// cannot be read at all and the chip stops at start-up. Either way no drive.
#[cfg(feature = "bench")]
fn void_record() -> bool {
    use torc_control::record::VOID_AT;
    extern "C" {
        static mut _record: [u8; BYTES];
    }
    let tail = (&raw mut _record).cast::<u32>().wrapping_add(VOID_AT / 4);
    let is_void = || (0..2).all(|n| unsafe { tail.add(n).read_volatile() } == 0);
    if is_void() {
        return true;
    }
    // The caller made sure of this. It is cheap to look again.
    if TIM1.bdtr().read().moe() || FLASH.sr().read().bsy() {
        return false;
    }
    if FLASH.cr().read().lock() {
        FLASH.keyr().write_value(0x4567_0123);
        FLASH.keyr().write_value(0xCDEF_89AB);
    }
    // Old error flags would block it. Writing them back clears them.
    let old = FLASH.sr().read();
    FLASH.sr().write_value(old);
    FLASH.cr().modify(|w| w.set_pg(true));
    // SAFETY: the record's own page, which holds nothing else and no code.
    unsafe {
        tail.write_volatile(0);
        cortex_m::asm::isb();
        tail.add(1).write_volatile(0);
    }
    cortex_m::asm::dsb();
    // Ends by itself after 83 µs. If not, the watchdog would end it.
    while FLASH.sr().read().bsy() {}
    let sr = FLASH.sr().read();
    FLASH.cr().modify(|w| w.set_pg(false));
    FLASH.cr().modify(|w| w.set_lock(true));
    let failed = sr.progerr() || sr.wrperr() || sr.pgaerr() || sr.sizerr() || sr.pgserr();
    !failed && is_void()
}

/// The chip's own serial number (RM0440, 96-bit unique device ID).
pub fn chip_id() -> [u32; 3] {
    // SAFETY: readable, aligned, never changes.
    unsafe { core::ptr::read_volatile(0x1FFF_7590 as *const [u32; 3]) }
}

pub fn reset_cause() -> ResetCause {
    let watchdog = RCC.csr().read().iwdgrstf();
    RCC.csr().modify(|w| w.set_rmvf(true));
    if watchdog { ResetCause::Watchdog } else { ResetCause::Normal }
}

/// Configure every pin from the table in [`pins`]. Levels are set before the
/// mode, so no output glitches.
pub fn pins() {
    RCC.ahb2enr().modify(|w| {
        w.set_gpioaen(true);
        w.set_gpioben(true);
        w.set_gpiofen(true);
    });
    RCC.apb1enr1().modify(|w| w.set_pwren(true));
    RCC.apb1enr1().read();
    // Otherwise a high level on PA9 or PA10 switches on pull-downs on PB4 and PB6.
    PWR.cr3().modify(|w| w.set_ucpd1_dbdis(true));

    for pin in pins::ALL {
        let (gpio, n) = (port(pin.port), pin.number as usize);
        let mode = match pin.mode {
            pins::Mode::Untouched => continue,
            pins::Mode::Analog => gpio::Moder::ANALOG,
            pins::Mode::Input | pins::Mode::InputPullUp => gpio::Moder::INPUT,
            pins::Mode::Output(level) => {
                set(pin, level);
                gpio::Moder::OUTPUT
            }
            pins::Mode::Alternate(function) => {
                gpio.afr(n / 8).modify(|w| w.set_afr(n % 8, function));
                gpio::Moder::ALTERNATE
            }
        };
        let pull = if pin.mode == pins::Mode::InputPullUp {
            gpio::Pupdr::PULL_UP
        } else {
            gpio::Pupdr::FLOATING
        };
        gpio.pupdr().modify(|w| w.set_pupdr(n, pull));
        gpio.ospeedr().modify(|w| w.set_ospeedr(n, gpio::Ospeedr::HIGH_SPEED));
        gpio.moder().modify(|w| w.set_moder(n, mode));
    }
}

/// Start the 160 MHz clock tree. Returns whether it runs from Y1.
///
/// Without Y1 the chip runs from its own oscillator, so it can hold everything
/// off and be debugged, but the drive will not arm and CAN stays silent.
pub fn clocks() -> bool {
    let external = !cfg!(feature = "internal-clock") && start_external();
    let (pll, source) = if external {
        (clock::EXTERNAL, rcc::Pllsrc::HSE)
    } else {
        (clock::INTERNAL, rcc::Pllsrc::HSI)
    };

    // RM 6.1.5: above 150 MHz use boost mode, and step up through half speed.
    PWR.cr5().modify(|w| w.set_r1mode(false));
    FLASH.acr().modify(|w| {
        w.set_latency(Latency::WS4);
        w.set_prften(true);
        w.set_icen(true);
        w.set_dcen(true);
    });
    wait("flash", || FLASH.acr().read().latency() == Latency::WS4);

    RCC.pllcfgr().write(|w| {
        w.set_pllsrc(source);
        w.set_pllm(rcc::Pllm::from_bits(pll.m - 1));
        w.set_plln(rcc::Plln::from_bits(pll.n));
        w.set_pllr(rcc::Pllr::DIV2);
        w.set_pllren(true);
        w.set_pllq(rcc::Pllq::DIV4);
        w.set_pllqen(true);
    });
    RCC.cr().modify(|w| w.set_pllon(true));
    wait("pll", || RCC.cr().read().pllrdy());

    RCC.cfgr().modify(|w| w.set_hpre(rcc::Hpre::DIV2));
    RCC.cfgr().modify(|w| w.set_sw(rcc::Sw::PLL1_R));
    wait("switch", || RCC.cfgr().read().sws() == rcc::Sw::PLL1_R);
    // At least 1 µs at half speed.
    cortex_m::asm::delay(200);
    RCC.cfgr().modify(|w| w.set_hpre(rcc::Hpre::DIV1));

    // A failure of Y1 from here on trips the timer break and raises NMI.
    if external {
        RCC.cr().modify(|w| w.set_csson(true));
    }
    RCC.ccipr().modify(|w| w.set_fdcansel(rcc::Fdcansel::PLL1_Q));
    RCC.ahb2enr().modify(|w| {
        w.set_adc12en(true);
        w.set_dac3en(true);
    });
    RCC.apb2enr().modify(|w| {
        w.set_syscfgen(true);
        w.set_tim1en(true);
        w.set_spi1en(true);
    });
    RCC.ahb1enr().modify(|w| {
        w.set_dma1en(true);
        w.set_dmamux1en(true);
    });
    RCC.apb1enr1().modify(|w| {
        w.set_tim3en(true);
        w.set_tim4en(true);
        w.set_fdcanen(external);
    });
    RCC.apb1enr1().read();
    external
}

fn start_external() -> bool {
    RCC.cr().modify(|w| w.set_hsebyp(true));
    RCC.cr().modify(|w| w.set_hseon(true));
    // Still on the 16 MHz reset clock. Each round takes at least 8 cycles.
    let rounds = (clock::EXTERNAL_START * clock::INTERNAL.input_hz as f32) as u32 / 8;
    if (0..rounds).any(|_| {
        cortex_m::asm::delay(8);
        RCC.cr().read().hserdy()
    }) {
        return true;
    }
    RCC.cr().modify(|w| w.set_hseon(false));
    false
}

/// Comparators on the current amplifiers, straight into the timer break.
fn comparators() {
    DAC3.mcr().modify(|w| {
        // The DAC sits on the 160 MHz bus.
        w.set_hfsel(1);
        for n in 0..2 {
            w.set_mode(n, dac::Mode::NORMAL_INT_BUFDIS);
        }
    });
    for n in 0..2 {
        DAC3.dhr12r(n).write(|w| w.set_dhr(reg::comparator_code()));
        DAC3.cr().modify(|w| w.set_en(n, true));
    }
    wait("dac", || (0..2).all(|n| DAC3.dor(n).read().dor() == reg::comparator_code()));

    // Inputs + are PA1, PA0 and PB0. DACA is DAC3 channel 1 for COMP1 and
    // COMP3 and channel 2 for COMP4 (RM table 196).
    for comparator in [COMP1, COMP3, COMP4] {
        comparator.csr().modify(|w| {
            w.set_inpsel(false);
            w.set_inmsel(comp::Inm::DACA);
            w.set_hyst(comp::Hysteresis::HYST10M);
            w.set_polarity(comp::Polarity::NOT_INVERTED);
            w.set_en(true);
        });
        // Read-only until reset.
        comparator.csr().modify(|w| w.set_lock(true));
    }
}

/// TIM1: three complementary pairs with dead time and break, and the ADC trigger.
fn bridge_timer() {
    // A debugger halt stops this timer with its outputs off (RM 29.3.29). The
    // watchdog is deliberately not frozen: it also covers the brake output.
    DBGMCU.apb2fzr().modify(|w| w.set_tim1(true));
    SYSCFG.cfgr2().modify(|w| {
        w.set_cll(true); // CPU lockup trips the break
        w.set_eccl(true); // so does an uncorrectable flash error
    });

    TIM1.cr1().write(|w| {
        // Mode 2: compare flags rise only while counting up.
        w.set_cms(tim::Cms::CENTER_ALIGNED2);
        w.set_arpe(true);
    });
    TIM1.arr().write(|w| w.set_arr(reg::HALF_PERIOD));
    TIM1.rcr().write(|w| w.set_rep(0));
    for channel in pins::PHASE_CHANNEL {
        TIM1.ccmr_output(channel / 2).modify(|w| {
            w.set_ocm(channel % 2, tim::Ocm::PWM_MODE1);
            w.set_ocpe(channel % 2, true);
        });
    }
    // Channel 4 has no pin: its reference rises just before the peak and
    // triggers the ADCs.
    TIM1.ccmr_output(1).modify(|w| w.set_ocm(1, tim::Ocm::PWM_MODE2));
    TIM1.ccr(3).write(|w| w.set_ccr(reg::HALF_PERIOD - reg::SAMPLE_LEAD));
    TIM1.cr2().write(|w| w.set_mms2(tim::Mms2::COMPARE_OC4));
    idle_duties();
    TIM1.ccer().write_value(reg::outputs());
    TIM1.af1().write_value(reg::break_sources());
    // Last: this locks the configuration.
    TIM1.bdtr().write_value(reg::bdtr());
    TIM1.egr().write(|w| w.set_ug(true));
    TIM1.sr().write_value(reg::clear_trip());
    TIM1.cr1().modify(|w| w.set_cen(true));
}

/// All legs at half: no voltage across the motor in the part of a period
/// between switching on and the first real duties.
fn idle_duties() {
    for channel in pins::PHASE_CHANNEL {
        TIM1.ccr(channel).write(|w| w.set_ccr(reg::HALF_PERIOD / 2));
    }
}

/// TIM4 channel 1: brake chopper, high is on.
fn brake_timer() {
    TIM4.arr().write(|w| w.set_arr((reg::BRAKE_PERIOD_CYCLES - 1) as u16));
    TIM4.ccr(0).write(|w| w.set_ccr(0));
    TIM4.ccmr_output(0).modify(|w| {
        w.set_ocm(0, tim::Ocm::PWM_MODE1);
        w.set_ocpe(0, true);
    });
    TIM4.ccer().modify(|w| w.set_cce(0, true));
    TIM4.egr().write(|w| w.set_ug(true));
    TIM4.cr1().modify(|w| w.set_cen(true));
}

/// Both ADCs calibrated and on, injected group armed for the PWM trigger.
fn adcs() {
    ADC12_COMMON.ccr().modify(|w| {
        w.set_ckmode(adccommon::Ckmode::SYNC_DIV4);
        w.set_dual(adccommon::Dual::DUAL_J);
    });
    for adc in [ADC1, ADC2] {
        adc.cr().modify(|w| w.set_deeppwd(false));
        adc.cr().modify(|w| w.set_advregen(true));
        // The regulator needs 20 µs.
        cortex_m::asm::delay(clock::CORE_HZ / 40_000);
        adc.cr().modify(|w| w.set_adcal(true));
        wait("adc calibration", || !adc.cr().read().adcal());
        // ADEN must wait four ADC clocks after calibration.
        cortex_m::asm::delay(100);
        adc.isr().write(|w| w.set_adrdy(true));
        adc.cr().modify(|w| w.set_aden(true));
        wait("adc", || adc.isr().read().adrdy());

        adc.cfgr().modify(|w| w.set_jqdis(true));
        adc.smpr().modify(|w| {
            w.set_smp(1, SampleTime::CYCLES12_5);
            w.set_smp(2, SampleTime::CYCLES12_5);
            w.set_smp(sampling::BATTERY_CHANNEL as usize, SampleTime::CYCLES640_5);
            w.set_smp(sampling::TEMPERATURE_CHANNEL as usize, SampleTime::CYCLES640_5);
        });
        adc.smpr2().modify(|w| {
            w.set_smp(15 - 10, SampleTime::CYCLES12_5);
            w.set_smp(sampling::BUS_CHANNEL as usize - 10, SampleTime::CYCLES47_5);
        });
    }
}

/// Run from Y1 only: the internal oscillator is outside CAN's tolerance.
fn can_bus() {
    let can = FDCAN1;
    can.cccr().modify(|w| w.set_init(true));
    wait("can init", || can.cccr().read().init());
    can.cccr().modify(|w| w.set_cce(true));
    can.nbtp().write(|w| {
        w.set_nbrp(can::PRESCALER as u16 - 1);
        w.set_ntseg1(can::SEGMENT_1 as u8 - 1);
        w.set_ntseg2(can::SEGMENT_2 as u8 - 1);
        w.set_nsjw(can::SEGMENT_2 as u8 - 1);
    });
    // One filter per identifier we take, exactly, into FIFO 0. Drop the rest.
    let filters = [
        can::COMMAND_ID,
        #[cfg(feature = "bench")]
        can::bench::FIXED_ID,
        #[cfg(feature = "bench")]
        can::bench::CALIBRATE_ID,
    ];
    for (n, id) in filters.into_iter().enumerate() {
        let id = (id + settings::NODE as u16) as u32;
        FDCANRAM1.flssa(n).write_value(0b10 << 30 | 0b001 << 27 | id << 16 | 0x7FF);
    }
    can.rxgfc().write(|w| {
        w.set_lss(filters.len() as u8);
        w.set_lse(0);
        w.set_anfs(fdcan::Anfs::REJECT);
        w.set_anfe(fdcan::Anfe::REJECT);
        w.set_rrfs(true);
        w.set_rrfe(true);
        // A full FIFO overwrites its oldest entry: only the newest command counts.
        w.set_f0om(true);
    });
    can.cccr().modify(|w| w.set_init(false));
}

/// Reset the chip unless fed within 8 ms: 32 kHz / 4, 64 counts.
fn watchdog() {
    IWDG.kr().write(|w| w.set_key(iwdg::Key::START));
    IWDG.kr().write(|w| w.set_key(iwdg::Key::ENABLE));
    IWDG.pr().write(|w| w.set_pr(iwdg::Pr::DIVIDE_BY4));
    IWDG.rlr().write(|w| w.set_rl(63));
    wait("watchdog", || {
        let sr = IWDG.sr().read();
        !sr.pvu() && !sr.rvu()
    });
    feed();
}

fn feed() {
    IWDG.kr().write(|w| w.set_key(iwdg::Key::RESET));
}

// ------------------------------------------------------------------- SPI devices

/// Core cycles from chip select to the first clock: 125 ns, both devices want 100.
const SELECT_DELAY: u32 = 20;
/// Bound on polling loops inside the interrupt, about one PWM period.
const SPI_ROUNDS: u32 = 1000;

fn spi_mode(mode: SpiCr1) {
    SPI1.cr1().modify(|w| w.set_spe(false));
    SPI1.cr2().write(|w| {
        w.set_ds(spi::Ds::BITS16);
        w.set_frxth(spi::Frxth::HALF);
    });
    SPI1.cr1().write_value(mode);
}

/// Start reading the encoder: 48 bits at 10 MHz, 4.8 µs. The angle is latched
/// when chip select falls. The transmit side holds all three words, and the
/// receive side holds two, so [`finish_encoder`] must follow within 4.8 µs. If
/// it does not, the reading is dropped.
fn start_encoder() {
    // Leftovers of an earlier, abandoned transfer. Reading data, then status
    // also clears an overrun.
    while SPI1.sr().read().rxne() {
        SPI1.dr16().read();
    }
    set(pins::ENCODER_CS, false);
    cortex_m::asm::delay(SELECT_DELAY);
    for word in encoder::REQUEST {
        let _ = (0..SPI_ROUNDS).any(|_| SPI1.sr().read().txe());
        SPI1.dr16().write_value(word);
    }
}

fn finish_encoder() -> Result<u32, EncoderError> {
    let mut reply = [0u16; encoder::REQUEST.len()];
    let mut got = 0;
    for _ in 0..SPI_ROUNDS {
        let sr = SPI1.sr().read();
        if sr.ovr() {
            break;
        }
        if sr.rxne() {
            reply[got] = SPI1.dr16().read();
            got += 1;
            if got == reply.len() {
                break;
            }
        }
    }
    set(pins::ENCODER_CS, true);
    if got < reply.len() {
        return Err(EncoderError::NoReply);
    }
    encoder::parse(reply)
}

/// Send one frame to the gate driver without waiting: 13 µs at 1.25 MHz.
fn start_driver_frame(frame: u16) {
    spi_mode(reg::driver_spi());
    set(pins::DRIVER_CS, false);
    cortex_m::asm::delay(SELECT_DELAY);
    SPI1.dr16().write_value(frame);
}

/// Collect the reply in the next period and hand the bus back to the encoder.
fn finish_driver_frame() -> Option<u16> {
    let done = (0..SPI_ROUNDS).any(|_| SPI1.sr().read().rxne());
    let reply = done.then(|| SPI1.dr16().read());
    cortex_m::asm::delay(SELECT_DELAY);
    set(pins::DRIVER_CS, true);
    spi_mode(reg::encoder_spi());
    reply
}

/// Send one register frame to the encoder without waiting: 24 bits, 2.4 µs.
#[cfg(feature = "bench")]
#[inline(never)]
#[link_section = ".text.bench"]
fn start_register_frame(frame: [u8; 3]) {
    SPI1.cr1().modify(|w| w.set_spe(false));
    SPI1.cr2().write(|w| {
        w.set_ds(spi::Ds::BITS8);
        w.set_frxth(spi::Frxth::QUARTER);
    });
    SPI1.cr1().write_value(reg::encoder_spi());
    set(pins::ENCODER_CS, false);
    cortex_m::asm::delay(SELECT_DELAY);
    for byte in frame {
        SPI1.dr8().write_value(byte);
    }
}

/// Collect the reply in the next period and go back to reading angles.
#[cfg(feature = "bench")]
#[inline(never)]
#[link_section = ".text.bench"]
fn finish_register_frame() -> Option<[u8; 3]> {
    let mut reply = [0; 3];
    let done = reply.iter_mut().all(|byte| {
        let ready = (0..SPI_ROUNDS).any(|_| SPI1.sr().read().rxne());
        *byte = if ready { SPI1.dr8().read() } else { 0 };
        ready
    });
    set(pins::ENCODER_CS, true);
    spi_mode(reg::encoder_spi());
    cortex_m::asm::delay(SELECT_DELAY);
    done.then_some(reply)
}

// ------------------------------------------------------------------- slow inputs

/// Temperature and battery voltage, converted in turn between the fast samples.
#[derive(Clone, Copy)]
struct SlowInputs {
    temperature: u16,
    battery: u16,
    converting: u8,
}

impl SlowInputs {
    /// First readings, before the PWM trigger runs.
    fn start() -> Self {
        let mut slow = Self { temperature: 0, battery: 0, converting: sampling::TEMPERATURE_CHANNEL };
        slow.convert();
        let mut left = 2;
        wait("slow adc", || {
            left -= slow.poll() as u32;
            left == 0
        });
        slow
    }

    fn convert(&self) {
        ADC1.sqr1().write(|w| {
            w.set_l(0);
            w.set_sq(0, self.converting);
        });
        ADC1.cr().modify(|w| w.set_adstart(true));
    }

    /// Returns true when it took a reading.
    fn poll(&mut self) -> bool {
        // ADSTART falls at the end of the sequence, just after EOC.
        if !ADC1.isr().read().eoc() || ADC1.cr().read().adstart() {
            return false;
        }
        let counts = ADC1.dr().read().rdata(); // also clears EOC
        if self.converting == sampling::TEMPERATURE_CHANNEL {
            self.temperature = counts;
            self.converting = sampling::BATTERY_CHANNEL;
        } else {
            self.battery = counts;
            self.converting = sampling::TEMPERATURE_CHANNEL;
        }
        self.convert();
        true
    }
}

// ----------------------------------------------------------------- PWM interrupt

struct Control {
    drive: Drive,
    configurator: Configurator,
    driver_enabled: bool,
    driver_frame: bool,
    bridge_on: bool,
    sequence: sampling::Sequence,
    slow: SlowInputs,
    external_clock: bool,
    overrun: bool,
    last_start: Option<u32>,
    longest: u32,
    #[cfg(feature = "bench")]
    calibration: crate::calibration::Calibration,
    #[cfg(feature = "bench")]
    register_frame: bool,
}

fn arm_sequence(sequence: sampling::Sequence) {
    ADC1.jsqr().write_value(reg::injected(sequence.adc1_channels()));
    ADC2.jsqr().write_value(reg::injected(sequence.adc2_channels()));
    ADC1.cr().modify(|w| w.set_jadstart(true));
}

/// Stopping the master stops the slave, but not at the same instant.
fn stop_sequence() {
    ADC1.cr().modify(|w| w.set_jadstp(adc_stop()));
    let _ = (0..100)
        .any(|_| !ADC1.cr().read().jadstart() && !ADC2.cr().read().jadstart());
}

fn adc_stop() -> stm32_metapac::adc::vals::Adstp {
    stm32_metapac::adc::vals::Adstp::STOP
}

impl Control {
    /// One PWM period. Starts with the ADC trigger, just before the counter's
    /// peak, so the encoder latches its angle as the currents are sampled. Must
    /// end before the counter reaches zero.
    fn period(&mut self) {
        let start = cycles();
        TIM1.sr().write_value(reg::clear_sample_flag());
        let gap = self.last_start.map_or(0, |last| start.wrapping_sub(last));
        self.last_start = Some(start);

        let reply = if self.driver_frame { finish_driver_frame() } else { None };
        self.driver_frame = false;
        #[cfg(feature = "bench")]
        let register = if self.register_frame { finish_register_frame() } else { None };
        start_encoder();

        // Off within about 2 µs of the sample, not at the end of the tick. The
        // tick sees the same samples, or else the lost bridge, and latches.
        if self.bridge_on && self.over_trip() {
            TIM1.bdtr().modify(|w| w.set_moe(false));
        }

        // While that runs: everything that does not need the angle.
        self.report();
        self.slow.poll();
        #[cfg_attr(not(feature = "bench"), allow(unused_mut))]
        let mut command = free(|cs| COMMAND.borrow(cs).get());
        // Before and after a calibration the encoder needs a power cycle.
        #[cfg(feature = "bench")]
        if !self.calibration.allows_bridge() {
            command.enable = false;
        }
        let healthy = is_high(pins::DRIVER_FAULT);
        let frame = self.configurator.step(self.driver_enabled, healthy, reply);
        // The second pair of conversions ends 1.8 µs after the first.
        let sampled = (0..200).any(|_| ADC1.isr().read().jeos() && ADC2.isr().read().jeos());
        let read = |adc: stm32_metapac::adc::Adc| [0, 1].map(|n| adc.jdr(n).read().jdata());
        let (phase, bus) = self.sequence.sort(read(ADC1), read(ADC2));
        for adc in [ADC1, ADC2] {
            adc.isr().write(|w| {
                w.set_jeoc(true);
                w.set_jeos(true);
            });
        }

        let lost_bridge = self.bridge_on && !TIM1.bdtr().read().moe();
        let mut raw = RawInputs {
            phase,
            bus,
            battery: Some(self.slow.battery),
            temperature: self.slow.temperature,
            encoder: Err(EncoderError::NoReply),
            hardware_break: reg::tripped(TIM1.sr().read()) || lost_bridge,
            driver_fault: !healthy,
            driver_ready: self.configurator.ready(),
            clock_ok: self.external_clock,
            // Missing samples or a missed period are as bad as a late finish.
            overrun: self.overrun || !sampled || gap > reg::PERIOD_CYCLES * 3 / 2,
            command,
        };
        // Writing the flash stalls everything for two periods. The bridge is off
        // for good then, so a late interrupt means nothing.
        #[cfg(feature = "bench")]
        if !self.calibration.allows_bridge() {
            raw.overrun = false;
        }
        #[cfg(feature = "bench")]
        self.drive.fix_angle(free(|cs| FIXED.borrow(cs).get()));
        self.drive.prepare(&raw);
        raw.encoder = finish_encoder();
        let out = self.drive.finish(&raw);

        self.set_bridge(out.bridge);
        if out.clear_break {
            TIM1.sr().write_value(reg::clear_trip());
        }
        self.driver_enabled = out.driver_enable;
        set(pins::DRIVER_ENABLE, out.driver_enable);
        TIM4.ccr(0).write(|w| w.set_ccr(reg::brake_compare(out.brake)));

        // Counting up again means the duties missed their load point.
        let took = cycles().wrapping_sub(start);
        self.overrun = took > reg::HALF_PERIOD as u32 || TIM1.cr1().read().dir() == tim::Dir::UP;
        if self.overrun {
            self.set_bridge(Bridge::Off);
        }
        self.longest = self.longest.max(took);

        if let Some(frame) = frame {
            start_driver_frame(frame);
            self.driver_frame = true;
        }
        #[cfg(feature = "bench")]
        {
            self.register_frame = false;
            // Nothing to do with the bridge on, and no time to waste.
            if !self.bridge_on {
                if let Some(request) = free(|cs| CALIBRATE.borrow(cs).get()) {
                    self.calibrate(request, register);
                }
            }
        }
    }

    /// After the duties are written, so it is not in the way of the bridge.
    #[cfg(feature = "bench")]
    #[inline(never)]
    #[link_section = ".text.bench"]
    fn calibrate(&mut self, request: crate::calibration::Request, reply: Option<[u8; 3]>) {
        let frame = self.calibration.step(
            Some(request),
            !self.driver_frame,
            free(|cs| VOIDED.borrow(cs).get()),
            reply,
        );
        free(|cs| PROGRESS.borrow(cs).set(self.calibration.progress()));
        self.register_frame = frame.is_some();
        if let Some(frame) = frame {
            start_register_frame(frame);
        }
    }

    /// Wait for the pair of phases sampled at the peak and check only those.
    /// Missing samples count as too much current.
    #[inline(always)]
    fn over_trip(&self) -> bool {
        let sampled = (0..50).any(|_| ADC1.isr().read().jeoc() && ADC2.isr().read().jeoc());
        let counts = [ADC1, ADC2].map(|adc| adc.jdr(0).read().jdata());
        !sampled || self.drive.over_trip([self.sequence.adc1[0], self.sequence.adc2], counts)
    }

    /// Count the last period, and describe it if the main loop has asked.
    fn report(&self) {
        free(|cs| {
            let ticks = TICKS.borrow(cs);
            ticks.set(ticks.get().wrapping_add(1));
            if REPORT_WANTED.borrow(cs).replace(false) {
                REPORT.borrow(cs).set(Some((self.drive.telemetry(), self.longest)));
            }
        });
    }

    fn set_bridge(&mut self, bridge: Bridge) {
        let Bridge::On { duty, unsampled } = bridge else {
            TIM1.bdtr().modify(|w| w.set_moe(false));
            idle_duties();
            self.bridge_on = false;
            return;
        };
        for (duty, channel) in duty.into_iter().zip(pins::PHASE_CHANNEL) {
            TIM1.ccr(channel).write(|w| w.set_ccr(reg::compare(duty)));
        }
        let sequence = sampling::Sequence::skipping(unsampled);
        if sequence != self.sequence {
            stop_sequence();
            arm_sequence(sequence);
            self.sequence = sequence;
        }
        // MOE is only ever set here, on the way from off to on, and never over
        // a trip that arrived after the inputs were read. The flag stays set,
        // so the next tick reports it.
        if !self.bridge_on {
            self.bridge_on = true;
            if !reg::tripped(TIM1.sr().read()) {
                TIM1.bdtr().modify(|w| w.set_moe(true));
                // A trip between the check and the write.
                if reg::tripped(TIM1.sr().read()) {
                    TIM1.bdtr().modify(|w| w.set_moe(false));
                }
            }
        }
    }
}

#[interrupt]
fn TIM1_CC() {
    static mut STATE: Option<Control> = None;
    if STATE.is_none() {
        *STATE = free(|cs| CONTROL.borrow(cs).borrow_mut().take());
    }
    if let Some(control) = STATE {
        control.period();
    }
}

// --------------------------------------------------------------------- main loop

/// Start everything and never return.
pub fn run(drive: Drive, external_clock: bool, mut core: cortex_m::Peripherals) -> ! {
    comparators();
    bridge_timer();
    brake_timer();
    adcs();
    spi_mode(reg::encoder_spi());
    if external_clock {
        can_bus();
    }
    let slow = SlowInputs::start();
    let sequence = sampling::Sequence::skipping(0);
    let control = Control {
        drive,
        configurator: Configurator::default(),
        driver_enabled: false,
        driver_frame: false,
        bridge_on: false,
        sequence,
        slow,
        external_clock,
        overrun: false,
        last_start: None,
        longest: 0,
        #[cfg(feature = "bench")]
        calibration: Default::default(),
        #[cfg(feature = "bench")]
        register_frame: false,
    };
    free(|cs| CONTROL.borrow(cs).replace(Some(control)));
    // Nothing may interrupt the PWM interrupt except NMI and faults.
    unsafe {
        core.NVIC.set_priority(Interrupt::TIM1_CC, 0);
        NVIC::unmask(Interrupt::TIM1_CC);
    }
    watchdog();
    arm_sequence(sequence);
    TIM1.sr().write_value(reg::clear_sample_flag());
    TIM1.dier().write(|w| w.set_ccie(3, true));
    main_loop(external_clock)
}

/// Four silent periods mean the sampling interrupt has died.
const STALL_CYCLES: u32 = 4 * reg::PERIOD_CYCLES;
/// Status every 10 ms.
const STATUS_CYCLES: u32 = clock::CORE_HZ / 100;

fn main_loop(external_clock: bool) -> ! {
    let mut ticks = 0;
    let mut last_tick = cycles();
    let mut last_status = last_tick;
    loop {
        let now_ticks = free(|cs| TICKS.borrow(cs).get());
        let now = cycles();
        if now_ticks != ticks {
            ticks = now_ticks;
            last_tick = now;
            feed();
        } else if now.wrapping_sub(last_tick) > STALL_CYCLES {
            // Duties would stay frozen until the watchdog bites. Do not wait for it.
            all_off();
            loop {
                cortex_m::asm::nop();
            }
        }
        if external_clock {
            receive();
        }
        // Once, and only when the bridge is off until power-off.
        #[cfg(feature = "bench")]
        if free(|cs| PROGRESS.borrow(cs).get().blocked && VOIDED.borrow(cs).get().is_none()) {
            let voided = void_record();
            free(|cs| VOIDED.borrow(cs).set(Some(voided)));
        }
        if now.wrapping_sub(last_status) >= STATUS_CYCLES {
            last_status = now;
            // The answer to the previous request, 10 ms old.
            let report = free(|cs| {
                REPORT_WANTED.borrow(cs).set(true);
                REPORT.borrow(cs).get()
            });
            if let Some((telemetry, longest)) = report {
                led(match telemetry.faults.is_empty() {
                    false => Led::Fault,
                    true if now >> 26 & 1 == 0 => Led::Healthy,
                    true => Led::Off,
                });
                if telemetry.faults.contains(Fault::LockedOut) {
                    remember_lock_out();
                }
                if external_clock {
                    send(can::STATUS_ID, can::status(&telemetry));
                    send(can::MOTION_ID, can::motion(&telemetry, longest));
                    // The three transmit buffers are just enough.
                    #[cfg(feature = "bench")]
                    if free(|cs| CALIBRATE.borrow(cs).get()).is_some() {
                        send(can::bench::PROGRESS_ID, can::bench::progress(&free(|cs| PROGRESS.borrow(cs).get())));
                    } else {
                        send(can::bench::ENCODER_ID, can::bench::encoder(&telemetry));
                    }
                }
            }
        }
    }
}

/// Words per message buffer.
const BUFFER_WORDS: usize = 18;

fn receive() {
    let can = FDCAN1;
    // Bus-off sets INIT. Clearing it starts the standard recovery sequence.
    if can.psr().read().bo() {
        can.cccr().modify(|w| w.set_init(false));
    }
    let status = can.rxfs(0).read();
    if status.ffl() == 0 {
        return;
    }
    let slot = status.fgi() as usize;
    let word = |n| FDCANRAM1.rxfifo0(slot * BUFFER_WORDS + n).read();
    let length = (word(1) >> 16 & 0xF) as usize;
    let data = word(2).to_le_bytes();
    #[cfg(feature = "bench")]
    let id = (word(0) >> 18 & 0x7FF) as u16;
    can.rxfa(0).write(|w| w.set_fai(slot as u8));
    #[cfg(feature = "bench")]
    if id == can::bench::FIXED_ID + settings::NODE as u16 {
        if let Some(request) = data.get(..length).and_then(can::bench::fixed_angle) {
            free(|cs| FIXED.borrow(cs).set(Some(request)));
        }
        return;
    }
    #[cfg(feature = "bench")]
    if id == can::bench::CALIBRATE_ID + settings::NODE as u16 {
        if let Some(request) = data.get(..length).and_then(can::bench::calibrate) {
            free(|cs| CALIBRATE.borrow(cs).set(Some(request)));
        }
        return;
    }
    if let Some(command) = data.get(..length).and_then(can::command) {
        free(|cs| COMMAND.borrow(cs).set(command));
    }
}

/// Queue a frame, or drop it if nobody is taking them.
fn send(id: u16, data: [u8; 8]) {
    let status = FDCAN1.txfqs().read();
    if status.tfqf() {
        return;
    }
    let slot = status.tfqpi() as usize;
    let word = |n| -> Reg<u32, RW> { FDCANRAM1.txbuf(slot * BUFFER_WORDS + n) };
    word(0).write_value(((id + settings::NODE as u16) as u32) << 18);
    word(1).write_value(8 << 16);
    let [a, b, c, d, e, f, g, h] = data;
    word(2).write_value(u32::from_le_bytes([a, b, c, d]));
    word(3).write_value(u32::from_le_bytes([e, f, g, h]));
    FDCAN1.txbar().write(|w| w.set_ar(slot, true));
}

const _: () = assert!(settings::NODE <= can::MAX_NODE);
