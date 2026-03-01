//! Brain-side TORC fleet management.
//!
//! Runs on the main computer (Jetson, Pi, laptop). Discovers nodes, assigns
//! roles, monitors heartbeats, controls PoE power, and records all traffic.
//!
//! # Usage
//!
//! ```rust,ignore
//! use torc_brain::{Fleet, Manifest, NodeSpec, Role};
//!
//! let manifest = Manifest::new(vec![
//!     NodeSpec::new(1, Role::Motor, "motor-fl"),
//!     NodeSpec::new(2, Role::Motor, "motor-fr"),
//!     NodeSpec::new(3, Role::Motor, "motor-rl"),
//!     NodeSpec::new(4, Role::Motor, "motor-rr"),
//!     NodeSpec::new(5, Role::Tool, "gantry"),
//! ]);
//!
//! let fleet = Fleet::new(manifest);
//! fleet.run().await; // discovers nodes, assigns roles, monitors health
//! ```

pub mod discovery;
pub mod fleet;
pub mod power;
pub mod recorder;
pub mod watchdog;

pub use fleet::{Fleet, Manifest, NodeSpec, Role};
