//! Role implementations. Each role is a control loop that subscribes to
//! commands and publishes status on the appropriate topics.

pub mod motor;
pub mod lights;
pub mod stepper;
pub mod valve;
pub mod sensor;
pub mod passthrough;
