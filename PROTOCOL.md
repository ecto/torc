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

## CAN (torc A27)

DRAFT. Rev A27 has no Ethernet. It talks to its host over CAN: classic frames,
1 Mbit/s, 11-bit identifiers, node numbers 1 to 126. Numbers are little-endian.
Currents are phase amplitudes (peak, not RMS). Nothing here has run on hardware.

| ID | Direction | Name | Rate | State |
|----|-----------|------|------|-------|
| 0x100 + node | host → drive | Command | at least every 10 ms | in firmware, **without the supply limits** |
| 0x180 + node | drive → host | Limits | 100 Hz | **specified, not in firmware yet** |
| 0x200 + node | drive → host | Status | 100 Hz | in firmware |
| 0x280 + node | drive → host | Supply | 100 Hz | **specified, not in firmware yet** |
| 0x300 + node | drive → host | Motion | 100 Hz | in firmware |
| 0x380 + node | drive → host | Endurance | 10 Hz | **specified, not in firmware yet** |
| 0x400 + node | host → drive | Setup | before arming | **specified, not in firmware yet** |
| 0x480 + node | drive → host | Condition | 1 Hz and at changes | **proposed**, see `firmware/torc-a27/REPORTS.md` |
| 0x700 + node | drive → host | Identity | 1 Hz | **proposed**, same page |

The bytes of Command, Status and Motion are described in
`firmware/torc-a27/src/can.rs`.

A bench build is always node 127. It ignores Command and takes its own from 0x500
to 0x6FF, described in the same place. A normal build ignores those. **Nothing else
may use 0x500 to 0x6FF or node 127, and a bench build must not go on a robot.**

### Limits

Tells the host how much current it can have, and warns it before that drops, so
that it can put a load down first. Without it, a loaded joint sinks when the
drive reduces current by itself.

| Byte | Type | Meaning |
|------|------|---------|
| 0 | bits | Reasons, see below. 0: no reduction, none expected |
| 1 | u8 | Counter, +1 per frame, wraps |
| 2-3 | u16 | Motoring limit now [10 mA] |
| 4-5 | u16 | Braking limit now [10 mA] |
| 6-7 | u16 | Time until a limit drops further [ms] |

**Reasons.** A bit is set while that cause reduces a limit, and before it does,
as the warning. Several can be set at once.

| Bit | Reason | Reduces |
|-----|--------|---------|
| 0 | Voltage: the bus is too low or too high | low: motoring. High: braking |
| 1 | Board temperature | both |
| 2 | Phase heating, mostly at standstill | both |
| 3 | Supply current limit, see below | draw: motoring. Feedback: braking |
| 4-7 | Reserved: sent as 0, ignored by the host | |

**Limits.** The largest q current, in either direction, that the drive follows
right now. Braking means that torque and speed have opposite signs. Everything
else, standstill included, is motoring. A command above the limit is reduced to
it, not rejected. Both limits are 0 in self-check and when faulted; Status says
why. In the ready state they are what the drive would allow if it were enabled.

**Time.** Assumes that the current stays as it is, and gives the earliest drop
from any cause.

| Value | Meaning |
|-------|---------|
| 0 | A limit is dropping now |
| 1 to 65533 | Estimated time. Longer times are sent as 65533 |
| 65534 | A drop is possible at any time, but cannot be predicted |
| 65535 | No drop expected |

Phase heating follows from the current, so its time is a real countdown: a
current above what the drive can hold for ever starts one at once. Board
temperature is extrapolated and less certain. Low voltage depends on the pack
and on every other load, and the supply limit on the host, so both are sent as
65534. The time is an estimate, not a
promise, and it gets shorter if the current rises.

**What the host does**

- Reason set, time running or 65534: lower the current or put the load down.
- Never plan a move that needs more than the limit now.
- Hold loads below the holding limit in Endurance. Use more only for moves that
  end before the time does.
- Frames missing, or the counter standing still, for 200 ms: treat the time as
  up. Do not keep using the last limit.
- This frame does not announce faults. A fault turns the bridge off at once and
  without warning.

**How fast limits fall.** Phase heating and board temperature lower a limit
gradually, never in one step. The fastest rate will be stated here once the
heating curves exist. This promise does not cover low voltage, which can fall
within milliseconds, a lower supply limit from the host, or faults.

### Endurance

What the drive can hold, for planning ahead. Limits only says what is possible
now.

| Byte | Type | Meaning |
|------|------|---------|
| 0-1 | u16 | Holding limit: q current without a time limit, at standstill [10 mA] |
| 2-3 | u16 | Time at the middle current, from now [ms] |
| 4-5 | u16 | Time at the peak current, from now [ms] |
| 6 | u8 | Counter, +1 per frame, wraps |
| 7 | | Reserved: sent as 0, ignored by the host |

- The peak current is the drive's rating. The middle current is halfway between
  the holding limit and the peak.
- The times end when the limit starts to fall below that current. 0: not
  available now. 65535: no time limit. Longer times are sent as 65534.
- For a current in between, use the time of the next higher of the two. The real
  time is longer.
- All values assume standstill at the worst rotor angle, where one phase carries
  the most. A turning motor spreads the heat and lasts longer.
- They cover heat only, at the board temperature of now. They fall as the board
  warms up, and do not include voltage or supply limits.
- Using one current shortens the times for the others.

### Supply current limits

PROPOSED. The pack can only give, and take back, so much. The host divides that
between the drives, and sends each its share in every Command. The drives do not
divide it among themselves.

Command grows from 4 to 8 bytes:

| Byte | Type | Meaning |
|------|------|---------|
| 0-3 | | As today: flags, counter, q current |
| 4 | u8 | Draw limit: most supply current the drive may take [0.1 A] |
| 5 | u8 | Feedback limit: most supply current it may give back [0.1 A] |
| 6 | u8 | Limit counter, +1 each time the host works out the limits |
| 7 | | Reserved: sent as 0, ignored by the drive |

- **Range:** 0 to 254 (25.4 A). 255 is invalid.
- **Upper bound:** the drive has its own for each direction, set when it is
  built. A higher value is cut to it.
- **A lower limit counts at once.** It skips the slew limit of normal commands.
  Design target: supply current down within 3 ms of receiving it. The host
  should allow 10 ms.
- **Zero draw** means no motoring torque. It is not a fault.
- **Zero feedback** means that the drive brakes only as hard as its own losses
  and the motor's use up the energy. **A joint driven by its load then moves
  faster.** The host must not send it to a joint that is lowering a load. The
  same goes for a low fallback, which would apply if the host hangs.
- **Fallback.** When a limit is missing or invalid, or the limit counter has not
  changed for 30 ms, each limit becomes the smaller of its last valid value and
  a fixed fallback value. Losing a limit never raises it. A 4-byte Command
  counts as missing limits. After 100 ms without a new Command the bridge turns
  off, as today.
- There is no checksum. CAN has its own, and the counters show a host that only
  repeats itself.

Setup (0x400 + node) stores the fallback values until the next reset. It is
accepted only while the bridge is off, and Supply shows the values in use.
Without it the drive uses the ones it was built with.

| Byte | Type | Meaning |
|------|------|---------|
| 0 | u8 | Fallback draw limit [0.1 A] |
| 1 | u8 | Fallback feedback limit [0.1 A] |

Supply (0x280 + node) reports what the drive really uses:

| Byte | Type | Meaning |
|------|------|---------|
| 0 | bits | 0: draw limit is reducing current. 1: feedback limit is. 2: fallback in use |
| 1 | u8 | Limit counter these limits came from |
| 2 | u8 | Draw limit in use [0.1 A] |
| 3 | u8 | Feedback limit in use [0.1 A] |
| 4 | u8 | Fallback draw limit [0.1 A] |
| 5 | u8 | Fallback feedback limit [0.1 A] |
| 6-7 | i16 | Supply current, calculated, positive when drawing [10 mA] |

**Changing the shares.** The sum must stay under the pack's limit even if a
drive misses a Command:

1. Lower the drives that get less.
2. Wait 40 ms: up to 30 ms until a drive that hears nothing falls back, and
   10 ms for its current to drop.
3. Check in Supply that each of them uses the lower limit.
4. Only then raise the others. Count a drive that has not confirmed with the
   larger of its new limit and its fallback. **The fallback can be higher than
   the new limit**, so waiting alone is not enough.

When the pack's own limit falls, a drive that misses the Command keeps its old
limit for up to 30 ms. The pack has to tolerate that, or the host has to act
that much earlier. The fallback values of all drives together must also fit
under the lowest limit at which the pack is used.

**How the drive knows its supply current.** A27 has no sensor for it that the
processor can read. It is the sum over the three phases of duty times phase
current. Motor resistance and bus voltage do not enter, so a hot motor does not
change the error. Calculated for 3 mΩ shunts, gain 10, 24 kHz and 30 A, not
measured:

| Error | Size | Effect |
|-------|------|--------|
| Amplifier gain ±3 %, shunt and ADC reference about ±2 % (assumed) | ±5 % of the value | either way |
| Zero drift after calibration, 10 µV/°C over 60 °C | up to 0.35 A at full duty, near 0 at low speed | either way |
| Dead time, 0.5 µs | up to 0.7 A, in proportion to phase current, at any speed | draw reads high, feedback reads low |
| Switching loss and the board's own supply (estimated) | about 0.2 A | draw reads low, feedback reads high |

The firmware can correct for dead time, because it knows the current's
direction. What is left is covered by a reserve of **5 % + 0.6 A**, which the
drive takes off each limit itself, so the host does not add one. At low speed a
drive takes well under 1 A even at full torque, so there the fixed part
dominates: a draw limit of 0.6 A or less allows no motoring at all.

**Still open**

- The fallback values and the upper bounds.
- The holding limit, the times and the fastest rate, which need heating curves.
- The voltage at which the warning starts.
- The temperatures and the heating model.
