<p align="center">
<pre>
               ,  ,
              \  \ \
               \  \ \                  ___
                \  \_\              _/   \___
                 |  O O\          /  \___/ _ \       ╭────────────────────────────╮
                 |  ___/         /  ___/ \/ \/       │  "one cable. zero config.  │
                /  /            /  /   PoE++  \      │   me push wheel now."      │
          ,____/  /            (  (   ════════ )     ╰────────────────────────────╯
         /  _____/              \  \_________/
        /  /                     \___________/
       (  (        ──────────────── ═══════ ──
        \  \      ╱             ╱ ║ ╲       ╲
         \__\    ╱   PoE ──►  ╱  ║  ╲       ╲
              push!          ╱   ║   ╲
                            ◎────╨────◎
</pre>
</p>

<h1 align="center">torc</h1>
<p align="center">
  <strong>networked motor control over ethernet</strong><br/>
  one cable carries power + data. every node runs the same firmware.<br/>
  plug it in. it works.
</p>

<p align="center">
  <a href="#the-idea">the idea</a> ·
  <a href="#how-foc-works">how FOC works</a> ·
  <a href="#crates">crates</a> ·
  <a href="#protocol">protocol</a> ·
  <a href="#security">security</a> ·
  <a href="#hardware">hardware</a> ·
  <a href="#quick-start">quick start</a>
</p>

---

## the idea

a robot has motors. each motor needs a controller. today that means:

- a CAN bus (fragile, manually addressed, extra wiring)
- a VESC ($120 per motor)
- configuration files per node
- separate power and data cables

<p align="center">
  <img src="docs/img/wiring-mess.jpg" width="380" alt="BVR1 robot chassis with a mess of CAN wires, VESCs, and Wago connectors" />
  <img src="docs/img/dev-desk.jpg" width="380" alt="BVR2 robot chassis on a development desk with exposed wiring" />
</p>
<p align="center"><sub>the problem: 4 motors × (CAN + power + signal) = a lot of wires</sub></p>

**torc replaces all of that with a single ethernet cable per node.**

```
                        48V Battery
                            │
                      PoE++ Switch
                      ╱   │   │   ╲
                    ╱     │   │     ╲
                  ╱       │   │       ╲
            ┌─────┐  ┌─────┐ ┌─────┐  ┌─────┐
            │torc │  │torc │ │torc │  │torc │
            │node │  │node │ │node │  │node │
            └──┬──┘  └──┬──┘ └──┬──┘  └──┬──┘
               │        │      │        │          ← identical firmware
              ⚙️FL     ⚙️FR    ⚙️RL     ⚙️RR        ← roles assigned over the wire
```

every torc node boots with the same firmware. it probes its own hardware
("do I have a gate driver? hall sensors? an LED strip?"), announces itself
on the network via UDP multicast, and waits. a brain (Jetson, Pi, laptop)
sees the announcement, matches it to a fleet manifest, and assigns a role:
*"you are motor-fl. here is your PID config. go."*

a dead node is replaced in 30 seconds. unplug, plug in a new one, done.
no reprogramming, no config, no CAN IDs. the brain notices the new MAC,
re-assigns the role, and the wheel starts turning.

the PoE switch doubles as a hardware watchdog — if a node goes rogue, the
brain cuts its port power. no firmware can override a lack of electricity.

---

## how FOC works

field-oriented control is how you make a brushless motor *sing* instead
of *scream*. here's the full story, from "explain it to a child" up to
"here's the actual math."

### the hand-wavy version

a brushless motor has three coils arranged in a circle. to spin it, you
energize the coils in a pattern — like pushing someone on a merry-go-round
by tapping their shoulder at just the right moment.

dumb controllers just slam coils on and off (six-step commutation — loud,
jerky, cogging at low speed). FOC is smarter: it reads the motor's
position thousands of times per second and calculates the *exact* current
for each coil so the magnetic push is always perfectly tangent to the rotor.

the result: smooth, silent, efficient torque from zero to max RPM.

### the pipeline

```
  ┌─────────────┐
  │ hall sensors │─── 3 bits ──►  θ_e (electrical angle)
  │ or encoder  │                   │
  └─────────────┘                   │
                                    ▼
  ┌─────────────┐             ┌──────────┐            ┌──────────┐
  │   3× ADC    │── I_a ───► │  Clarke   │── I_α ──► │   Park   │── I_d ──►
  │ (shunt amp) │── I_b ───► │ transform │── I_β ──► │transform │── I_q ──►
  │             │── I_c ───► │  (a,b,c   │           │ (α,β →   │
  └─────────────┘            │   → α,β)  │           │   d,q)   │
                             └──────────┘            └─────┬────┘
                                                           │
      what you want                                        │ what you have
    ┌──────────────┐                                       │
    │ I_d_ref = 0  │──►┌────────┐     ┌──────────┐   ┌────┴─────┐
    │ I_q_ref = τ  │──►│  2× PI │──►  │ inv Park │──►│   SVM    │──► PWM
    │ (from cmd)   │   │ control│     │ (d,q →   │   │(α,β →    │   hardware
    └──────────────┘   └────────┘     │   α,β)   │   │ 3 duty   │
                                      └──────────┘   │ cycles)  │
                                                      └──────────┘
```

the whole loop runs at 20–40 kHz. let's walk through each block.

### step 1: know where the rotor is

you need the **electrical angle** θ_e — the rotor's position in the
magnetic cycle (not the mechanical shaft angle). for a motor with *p*
pole pairs, θ_e = *p* × θ_mechanical.

three hall sensors give you a crude 60° sector (6 valid states per
electrical revolution). torc interpolates between hall edges using the
measured angular velocity for smooth control at low speed:

```rust
// hall.rs — interpolated angle between edges
pub fn angle(&self, now_us: u64) -> f32 {
    let dt_s = (now_us - self.last_edge_us) as f32 * 1e-6;
    wrap_angle(self.sector_angle + self.velocity * dt_s)
}
```

an incremental encoder (say, 4096 CPR after quadrature) gives much finer
resolution. torc supports both — you get what your hardware has.

### step 2: Clarke transform — collapse 3 phases to 2

three phase currents I_a, I_b, I_c are redundant (they always sum to zero
in a balanced system, by Kirchhoff). the Clarke transform projects them
onto two orthogonal axes — think of it as dropping a shadow from 3D to 2D:

```
  I_α = ⅔ (I_a − ½I_b − ½I_c)
  I_β = ⅔ (√3/2 · I_b − √3/2 · I_c)
```

geometrically, α points along phase A, and β is 90° from it in the stator
frame. this is the **power-invariant** form (scaling factor ⅔), which
preserves the amplitude of the voltage/current vectors.

```rust
// clarke.rs
pub fn forward(i_a: f32, i_b: f32, i_c: f32) -> [f32; 2] {
    let alpha = TWO_THIRDS * (i_a - 0.5 * i_b - 0.5 * i_c);
    let beta  = TWO_THIRDS * (SQRT3_OVER_2 * i_b - SQRT3_OVER_2 * i_c);
    [alpha, beta]
}
```

<details>
<summary><b>for the curious: why this works</b></summary>

the Clarke transform is the matrix:

```
      ⎡  1    −1/2    −1/2  ⎤
T = ⅔ ⎢                     ⎥
      ⎣  0    √3/2   −√3/2  ⎦
```

this maps the three 120°-separated phase axes onto a cartesian (α, β) plane.
the ⅔ factor comes from requiring power invariance:

  P = ³⁄₂ (v_α · i_α + v_β · i_β) = v_a·i_a + v_b·i_b + v_c·i_c

without it you'd need a ³⁄₂ in your power equation (the "amplitude-invariant"
convention used by some textbooks — equally valid, just annoying).

the inverse is the pseudoinverse of T, which happens to be T^T scaled, giving
back three balanced phases from any (α, β) pair.
</details>

### step 3: Park transform — freeze the spinning frame

the Clarke outputs still wobble sinusoidally as the rotor spins. the
Park transform rotates the reference frame to *ride along with the rotor*,
like jumping onto the merry-go-round. in this rotating (d, q) frame,
steady-state currents become DC values — much easier to control with a
simple PI loop.

```
  I_d =  I_α · cos(θ_e) + I_β · sin(θ_e)
  I_q = −I_α · sin(θ_e) + I_β · cos(θ_e)
```

- **I_d** (direct axis): aligned with the rotor flux. you want this at
  zero — pushing along the magnet does nothing useful, just heats the coil.
- **I_q** (quadrature axis): perpendicular to the flux. this is your
  **torque-producing current**. torque = ³⁄₂ · *p* · λ_m · I_q.

```rust
// park.rs
pub fn forward(alpha: f32, beta: f32, theta: f32) -> [f32; 2] {
    let (cos_t, sin_t) = (cos(theta), sin(theta));
    let d =  alpha * cos_t + beta * sin_t;
    let q = -alpha * sin_t + beta * cos_t;
    [d, q]
}
```

<details>
<summary><b>for the curious: the dq0 transform and why I_d = 0</b></summary>

the Park transform is a rotation matrix R(θ):

```
⎡I_d⎤   ⎡ cos θ   sin θ⎤ ⎡I_α⎤
⎢   ⎥ = ⎢               ⎥ ⎢   ⎥
⎣I_q⎦   ⎣−sin θ   cos θ⎦ ⎣I_β⎦
```

in steady state with the frame locked to the rotor, I_d and I_q are DC.
the voltage equation in the dq frame is:

```
V_d = R·I_d + L_d · dI_d/dt − ω_e · L_q · I_q
V_q = R·I_q + L_q · dI_q/dt + ω_e · L_d · I_d + ω_e · λ_m
```

where ω_e is the electrical angular velocity, L_d/L_q are the d/q
inductances (equal for surface-mount permanent magnets, different for
interior PM motors — the reluctance torque term), and λ_m is the permanent
magnet flux linkage.

setting I_d = 0 is the **maximum torque per ampere (MTPA)** strategy for
surface PM motors. for interior PM motors you'd use a negative I_d to
exploit reluctance torque, but that's a story for another day (and another
lookup table).

the back-EMF term ω_e · λ_m in the q-axis equation is what makes the motor
act like a generator when you're not driving it — and why field weakening
(injecting negative I_d at high speed) lets you exceed the base speed at
the cost of reduced torque.
</details>

### step 4: PI controllers — the brain of the loop

two independent PI controllers close the loop in the dq frame:

- **d-axis PI**: drives I_d → 0 (minimize useless flux current)
- **q-axis PI**: drives I_q → I_q_ref (your torque command)

```rust
// pid.rs — PI with anti-windup
pub fn update(&mut self, error: f32, dt: f32) -> f32 {
    self.integral += error * dt;
    let output = self.kp * error + self.ki * self.integral;
    let clamped = clamp(output, self.output_min, self.output_max);
    // anti-windup: undo integration if saturated
    if (clamped - output).abs() > 1e-6 {
        self.integral -= error * dt;
    }
    clamped
}
```

anti-windup prevents integral buildup when the output is saturated (e.g.,
at max voltage). without it, reversing direction after full throttle would
have a horrible lag while the integrator drains.

the PI outputs are V_d and V_q — voltages in the rotating frame. these
are what you *want* the motor to feel.

### step 5: inverse Park → SVM → PWM

the inverse Park transform rotates V_d, V_q back to the stationary frame
(V_α, V_β). then space vector modulation converts that voltage vector
into three PWM duty cycles for the half-bridge FETs.

```rust
// svm.rs — center-aligned space vector modulation
pub fn modulate(v_alpha: f32, v_beta: f32, v_bus: f32) -> [f32; 3] {
    // inverse Clarke to get phase voltages
    let v_a = v_alpha;
    let v_b = (-v_alpha + sqrt(3.0) * v_beta) * 0.5;
    let v_c = (-v_alpha - sqrt(3.0) * v_beta) * 0.5;
    // center-aligned: shift for symmetric PWM
    let v_offset = -(max3(v_a, v_b, v_c) + min3(v_a, v_b, v_c)) * 0.5;
    let scale = 1.0 / v_bus;
    [
        clamp((v_a + v_offset) * scale + 0.5, 0.0, 1.0),
        clamp((v_b + v_offset) * scale + 0.5, 0.0, 1.0),
        clamp((v_c + v_offset) * scale + 0.5, 0.0, 1.0),
    ]
}
```

<details>
<summary><b>for the curious: why SVM beats sinusoidal PWM</b></summary>

sinusoidal PWM directly modulates each phase as a sine wave, capping DC bus
utilization at ~86.6% (the inscribed circle of the voltage hexagon).

SVM injects a common-mode zero-sequence component — the `v_offset` above.
this effectively adds a third harmonic to each phase (which cancels in the
line-to-line voltage), pushing bus utilization to ~100% (the full hexagon).
that's **15.5% more voltage** from the same bus, which means more torque at
high speed, or the same torque with less current (less heat).

the center-aligned variant also minimizes switching transitions per cycle
(each phase switches once), reducing switching losses and EMI. it's
equivalent to the standard sector-based SVM algorithm but far simpler to
implement.

for a proof that the zero-sequence injection is optimal, see Holtz (1992),
"Pulsewidth Modulation for Electronic Power Conversion," *Proc. IEEE*.
</details>

### putting it all together

one full FOC iteration, every 25–50 μs:

```rust
let theta  = hall.angle(now_us);               // where is the rotor?
let [i_a, i_b, i_c] = read_phase_currents();  // what's happening now?
let [i_α, i_β] = clarke::forward(i_a, i_b, i_c);
let [i_d, i_q] = park::forward(i_α, i_β, theta);
let v_d = pi_d.update(0.0 - i_d, dt);         // d-axis: push I_d → 0
let v_q = pi_q.update(iq_ref - i_q, dt);      // q-axis: track torque cmd
let [v_α, v_β] = park::inverse(v_d, v_q, theta);
let duties = svm::modulate(v_α, v_β, v_bus);
set_pwm(duties);                               // fire the FETs
```

that's it. ~20 lines of math between "read sensors" and "actuate motor."
torc-foc is 7 files, ~300 lines of code, `no_std`, zero dependencies
beyond `libm`. you can run it on an ESP32 or in a simulation.

---

## crates

```
┌─────────────────────────────────────────────────────────┐
│                        torc-cli                         │  CLI tool
├──────────────────────┬──────────────────────────────────┤
│     torc-brain       │          torc-node               │  fleet / node
├──────────────────────┴──────────────────────────────────┤
│                     torc-protocol                       │  wire format
├─────────────────────────────────────────────────────────┤
│                       torc-foc                          │  pure math
└─────────────────────────────────────────────────────────┘
```

| crate | what it does | `no_std` |
|---|---|---|
| **torc-foc** | clarke, park, SVM, PI, hall, encoder. pure math, zero deps. use it in your own project — no torc network required. | yes |
| **torc-protocol** | 16-byte frame header, topic registry, message types, HMAC-SHA256 auth, Ed25519 OTA signing. postcard-encoded, serde-compatible. | yes |
| **torc-node** | node framework: mDNS discovery, UDP multicast pub/sub, heartbeat, time sync, role config, secure OTA receiver. | yes + alloc |
| **torc-brain** | brain-side: fleet manifest, capability matching, role assignment, PoE switch power control, heartbeat watchdog. | no (std) |
| **torc-cli** | `torc discover`, `torc monitor`, `torc flash`, `torc power`. | no (std) |

**torc-foc is standalone.** you can use it in a VESC fork, an STM32 bare-metal
project, a Simulink-to-C pipeline, or a browser WASM simulation. it has
no opinion about your hardware, your network, or your life choices.

---

## protocol

UDP multicast over standard ethernet. 16-byte header + postcard payload.

```
 0       1       2       3       4       5       6       7
+-------+-------+-------+-------+-------+-------+-------+-------+
| 0x7C  | flags | topic_id (u16 BE)     | sequence (u32 BE)     |
+-------+-------+-------+-------+-------+-------+-------+-------+
| timestamp_us (u64 BE)                                         |
+-------+-------+-------+-------+-------+-------+-------+-------+
| payload ...                                              | tag?|
+-------+-------+-------+-------+-------+-------+-------+-------+
```

13 well-known topics, each with its own multicast group:

| topic | rate | what |
|---|---|---|
| `/drive/cmd` | 50 Hz | velocity commands (linear + angular) |
| `/drive/status` | 100 Hz | RPM, current, voltage, temperature, faults |
| `/drive/estop` | event | emergency stop — any node can send, all must obey |
| `/torc/heartbeat` | 10 Hz | node alive + CPU load |
| `/torc/announce` | 5s | discovery: "I exist, here are my capabilities" |
| `/torc/assign` | event | brain → node: "you are motor-fl" |
| `/torc/time` | 10 Hz | time sync beacon (<100 μs accuracy) |
| `/torc/ota` | event | firmware chunks |

full spec in [PROTOCOL.md](PROTOCOL.md).

---

## security

torc runs on a closed robot LAN, but the external tool ports (M12 connectors)
mean anyone who plugs in is on the network. the security model:

| tier | topics | requirement |
|---|---|---|
| **critical** | `/drive/cmd`, `/torc/assign`, `/torc/ota` | HMAC-SHA256 required |
| **safety** | `/drive/estop` | unauthenticated OK (stopping is always safe) |
| **telemetry** | `/drive/status`, `/torc/heartbeat` | HMAC optional |
| **public** | `/torc/announce`, `/torc/time` | none |

- **frame auth**: truncated HMAC-SHA256 (16 bytes) with a 32-byte PSK
  provisioned at manufacturing. constant-time verification.
- **OTA signing**: Ed25519. private key on the build machine, public key
  burned into every node. firmware is rejected before writing a single
  byte if the signature is invalid.
- **rollback protection**: monotonic version counter. nodes reject firmware
  with a version ≤ the currently running version.
- **hardware kill**: the brain can cut PoE power to any port. no firmware
  can override a lack of electricity.

---

## hardware

reference board designs in `boards/` (CERN-OHL-P-2.0 licensed):

| board | description | BOM |
|---|---|---|
| **torc-motor-v1** | ESP32-S3 + DRV8301 + FETs. full FOC motor controller. | ~$29 |
| **torc-io-v1** | ESP32-S3 general purpose I/O node. | ~$12 |
| **torc-devkit-v1** | development board with headers and debug LEDs. | — |

compare: a VESC 75/300 is $120.

**motor controller boards A25, A26 and A27 must not be ordered or built.** see [`hardware/DO-NOT-ORDER.md`](hardware/DO-NOT-ORDER.md).

---

## quick start

```bash
cargo build                               # build everything
cargo test                                # 21 tests across all crates

cargo run -p torc-cli -- discover          # find nodes on the LAN
cargo run -p torc-cli -- monitor /drive/status
cargo run -p torc-cli -- flash motor-fl firmware.bin
```

use torc-foc in your own project:

```toml
[dependencies]
torc-foc = { git = "https://github.com/ecto/torc" }
```

```rust
use torc_foc::{clarke, park, pid, svm};

let theta = hall.angle(now_us);
let [i_α, i_β] = clarke::forward(i_a, i_b, i_c);
let [i_d, i_q] = park::forward(i_α, i_β, theta);
let v_d = pi_d.update(0.0 - i_d, dt);
let v_q = pi_q.update(iq_ref - i_q, dt);
let [v_α, v_β] = park::inverse(v_d, v_q, theta);
let duties = svm::modulate(v_α, v_β, v_bus);
```

---

## license

software: MIT OR Apache-2.0
hardware: CERN-OHL-P-2.0

---

<p align="center">
  <sub>made with ⚡ by <a href="https://github.com/ecto">ecto</a></sub><br/>
  <sub>torc the orc says: push wheel, not code. (ok, push both.)</sub>
</p>
