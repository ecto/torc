# TORC Wire Protocol

Version 0.1.0 — DRAFT

## Overview

TORC uses UDP multicast over standard Ethernet for pub/sub communication between
nodes. Every node on the same network segment can publish and subscribe to any
topic by joining the corresponding multicast group.

## Frame format

All frames share a 16-byte header followed by a variable-length payload.

```
 0       1       2       3       4       5       6       7
+-------+-------+-------+-------+-------+-------+-------+-------+
| magic (0x7C)  | flags         | topic_id (u16 BE)             |
+-------+-------+-------+-------+-------+-------+-------+-------+
| sequence (u32 BE)                                             |
+-------+-------+-------+-------+-------+-------+-------+-------+
| timestamp_us (u64 BE)                                         |
|                                                               |
+-------+-------+-------+-------+-------+-------+-------+-------+
| payload (postcard-encoded, variable length)                ...
+-------+-------+-------+-------+-------+-------+-------+-------+
```

### Fields

- **magic** (1 byte): `0x7C` — identifies a TORC frame.
- **flags** (1 byte): bit field.
  - bit 0: compressed (payload is zstd-compressed)
  - bit 1: reliable (sender expects ACK — reserved, not yet implemented)
  - bits 2-7: reserved (must be 0)
- **topic_id** (2 bytes, big-endian): identifies the topic. See Topic Registry.
- **sequence** (4 bytes, big-endian): per-publisher monotonic counter. Receivers
  detect gaps for loss monitoring.
- **timestamp_us** (8 bytes, big-endian): microseconds since epoch. Synchronized
  across nodes via time beacon.
- **payload**: postcard-encoded (serde-compatible, varint, no_std). Format
  defined per topic.

## Transport

- **Multicast group**: `239.42.{topic_group}.{topic_sub}` port `4900 + offset`
- **TTL**: 1 (link-local only, does not cross routers)
- **MTU**: payloads must fit in a single UDP datagram (≤1472 bytes on standard
  Ethernet). Fragmentation is not supported.

## Topic Registry

| Topic ID | Multicast Group | Port | Name | Rate | Description |
|----------|----------------|------|------|------|-------------|
| 0x0001 | 239.42.0.1 | 4901 | /drive/cmd | 50 Hz | Drive velocity commands |
| 0x0002 | 239.42.0.2 | 4902 | /drive/status | 100 Hz | Motor telemetry |
| 0x0003 | 239.42.0.3 | 4903 | /drive/estop | event | Emergency stop (any → all) |
| 0x0010 | 239.42.0.16 | 4916 | /tool/cmd | 50 Hz | Tool commands |
| 0x0011 | 239.42.0.17 | 4917 | /tool/status | 20 Hz | Tool telemetry |
| 0x0020 | 239.42.0.32 | 4932 | /sensor/imu | 200 Hz | IMU data |
| 0x0021 | 239.42.0.33 | 4933 | /sensor/adc | 100 Hz | Generic ADC readings |
| 0x0030 | 239.42.0.48 | 4948 | /power/status | 1 Hz | PoE switch port status |
| 0x00F0 | 239.42.0.240 | 5140 | /torc/heartbeat | 10 Hz | Node heartbeat |
| 0x00F1 | 239.42.0.241 | 5141 | /torc/time | 10 Hz | Time sync beacon |
| 0x00F2 | 239.42.0.242 | 5142 | /torc/announce | event | Node discovery announce |
| 0x00F3 | 239.42.0.243 | 5143 | /torc/assign | event | Role assignment (brain → node) |
| 0x00F4 | 239.42.0.244 | 5144 | /torc/ota | event | OTA firmware chunks |

Topic IDs 0x0001–0x00EF are application topics. 0x00F0–0x00FF are reserved for
TORC system topics.

## Discovery

Nodes announce themselves on `/torc/announce` at boot and every 5 seconds:

```rust
struct Announce {
    node_id: [u8; 6],    // MAC address
    name: Option<&str>,   // assigned name (if any)
    role: Option<&str>,   // assigned role (if any)
    fw_version: u32,      // firmware version (semver packed)
    capabilities: u32,    // bitfield: motor, stepper, led, adc, etc.
    uptime_s: u32,
}
```

The brain listens for announces, matches nodes to the fleet manifest by switch
port or capabilities, and sends role assignments on `/torc/assign`.

## Heartbeat

Every node publishes on `/torc/heartbeat` at 10 Hz:

```rust
struct Heartbeat {
    node_id: [u8; 6],
    status: u8,          // 0=idle, 1=running, 2=error, 3=updating
    error_code: u16,     // 0 = no error
    cpu_load: u8,        // percent (0-100)
}
```

If the brain stops receiving heartbeats from a node for 300ms, it can command
the PoE switch to cut power to that port (hardware kill).

## Time Sync

The brain publishes a time beacon on `/torc/time` at 10 Hz. Nodes measure the
one-way delay (assuming symmetric path on a switched LAN) and adjust their
clocks. Target sync accuracy: <100μs.

## Role Assignment

The brain sends role assignments on `/torc/assign`:

```rust
struct RoleAssignment {
    target_node_id: [u8; 6],
    role: &str,           // "motor", "stepper", "lights", "sensor", "valve"
    name: &str,           // "motor-fl", "gantry", "headlights"
    config: &[u8],        // role-specific config (postcard-encoded)
}
```

Nodes that receive a matching assignment configure themselves and begin
publishing/subscribing to the appropriate topics.

## Safety

### E-Stop

Any node can publish to `/drive/estop`. All motor nodes must subscribe and
immediately cease output within one control loop iteration. The e-stop message:

```rust
struct EStop {
    source_node_id: [u8; 6],
    reason: u8,           // 0=manual, 1=heartbeat_timeout, 2=overcurrent, 3=thermal
}
```

### PoE Hardware Kill

The brain can command the PoE switch to cut power to individual ports. This is
the final safety layer — independent of node firmware. A node whose logic power
is cut cannot drive its gate driver, and FETs default to high-impedance (off).
