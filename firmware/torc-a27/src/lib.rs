//! Board layer for torc A2.7: the STM32G431 side of [`torc_control`].
//!
//! Everything that can be checked without the chip lives in plain modules that
//! also build and test on the host. Only `hw` touches registers.
//!
//! ```text
//!  TIM1 peak ─► ADC1+ADC2 (two phases at once, third phase + bus)
//!                 └► interrupt ─► encoder over SPI ─► Drive::tick ─► TIM1 duties
//!  nFAULT, 3 comparators, clock failure, CPU lockup ─► TIM1 break (no software)
//! ```

#![no_std]

#[cfg(feature = "bench")]
pub mod calibration;
pub mod can;
pub mod clock;
pub mod driver;
pub mod encoder;
pub mod pins;
pub mod registers;
pub mod sampling;
pub mod settings;

#[cfg(target_os = "none")]
pub mod hw;
