//! Virtual TORC network.
//!
//! Spawns a brain + N simulated motor nodes in one process, communicating via
//! in-memory channels instead of real UDP multicast. Useful for:
//!
//! - Protocol development (iterate without hardware)
//! - Integration testing (verify brain↔node interaction)
//! - Demos (show the system working on a laptop)

fn main() {
    tracing_subscriber::fmt::init();
    tracing::info!("virtual TORC network — not yet implemented");

    // TODO:
    // 1. Create in-memory transport (crossbeam channels or tokio mpsc)
    // 2. Spawn brain task with a fleet manifest
    // 3. Spawn 4 simulated motor nodes (using torc-motor-model)
    // 4. Brain discovers nodes, assigns roles
    // 5. Brain publishes DriveCmd, nodes run simulated FOC, publish DriveStatus
    // 6. Print live status table
}
