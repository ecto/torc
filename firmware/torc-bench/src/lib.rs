//! Computer side of the torc A2.7 bench.
//!
//! One loop sends and listens. If it hangs or the program dies, the drive hears
//! nothing and turns off by itself (`Limits::command_timeout`, 0.1 s). On every
//! orderly way out, errors included, [`link::Link`] sends "off".

pub mod file;
pub mod frames;
pub mod link;
pub mod steps;

#[cfg(target_os = "linux")]
pub mod socket;
