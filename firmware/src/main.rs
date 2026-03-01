//! Universal TORC node firmware.
//!
//! Boot sequence:
//! 1. Hardware probe — detect what's physically connected (gate driver, LEDs, etc.)
//! 2. Network join — get IP via DHCP, begin mDNS announce
//! 3. Await role — listen for brain's role assignment (or idle if no brain)
//! 4. Run — execute the assigned role's control loop
//!
//! Every TORC node runs this exact binary. The role is determined at runtime,
//! not compile time. A dead node is replaced by plugging in any spare board.

mod hal;
mod probe;
mod roles;

fn main() {
    // --- 1. Platform init ---
    // TODO: ESP-IDF init (peripherals, event loop, NVS)
    // TODO: Ethernet init (RMII PHY, DHCP)

    // --- 2. Hardware probe ---
    let capabilities = probe::detect_hardware();
    println!("capabilities: {:?}", capabilities);

    // --- 3. Network join ---
    // TODO: Initialize TORC node (Node::new)
    // TODO: Start discovery publisher
    // TODO: Start heartbeat publisher
    // TODO: Subscribe to /torc/assign

    // --- 4. Await role assignment ---
    // TODO: Loop until brain sends us a RoleAssignment
    // TODO: Or timeout and enter idle mode

    // --- 5. Run role ---
    // match role {
    //     "motor" => roles::motor::run(config),
    //     "stepper" => roles::stepper::run(config),
    //     "lights" => roles::lights::run(config),
    //     "valve" => roles::valve::run(config),
    //     "sensor" => roles::sensor::run(config),
    //     "passthrough" => roles::passthrough::run(config),
    //     _ => roles::idle::run(),
    // }

    println!("torc firmware: not yet implemented (build for ESP32-S3)");
}
