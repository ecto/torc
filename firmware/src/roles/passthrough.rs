//! Legacy device bridge — CAN/UART passthrough for existing hardware.
//!
//! Bridges TORC topics to/from a CAN bus or UART device. Used for integrating
//! existing VESCs, ODrives, or other legacy motor controllers during migration.

// TODO: Subscribe to /drive/cmd, translate to VESC UART/CAN frames.
// Receive VESC status frames, publish as /drive/status.
