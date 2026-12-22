# torc-bench

The computer side of the torc A2.7 bench, for Linux with a SocketCAN adapter. The
steps are in [BRINGUP.md](../torc-a27/BRINGUP.md).

**Never used with a real board.** It is tested against the real drive code with a
simulated motor. The CAN socket itself is only compiled.

```sh
sudo ip link set can0 up type can bitrate 1000000
cargo run --release -- watch --log first.csv
```

A bench build is always node 127, the default. For a normal build give `--node`.
**A board with a bench build must not go on a robot.** The program says so whenever it
finds one. Flash the normal build first.

| Command | Does | Sends |
|---|---|---|
| `watch` | Shows what the drive reports | nothing |
| `torque AMPS SECONDS` | Torque current for a time | yes, after you type yes |
| `angle RECORD` | Encoder direction by hand, then two runs along a fixed angle; stores the mounting as "angle checked" if all agree. Needs a bench build | yes, after you type yes |
| `calibrate RECORD --encoder mt6826s` or `mt6835`, `--gear RATIO` | The encoder's self-calibration, bridge off, while somebody turns the shaft. The ratio is motor turns per output turn, 1 without a gearbox, and only gives the speed to turn at. Takes back "angle checked" when it starts, in the file and in the board's flash. Needs a bench build | yes, after you type yes, but nothing that turns the bridge on |
| `new RECORD` | Makes a record from a motor file, the chip's serial number and the motor's | nothing |
| `show RECORD` | Shows a record | nothing |
| `clear RECORD` | Takes back "angle checked" | nothing |

`--log FILE` writes every frame, both ways.

## How it stops the drive

- One loop sends and listens. If the program hangs, is killed or suspended, the
  drive hears nothing and turns off after 0.1 s. After such a gap the program does not
  carry on.
- Ctrl-C at a question quits.
- If it goes silent during a calibration, the drive cancels it. It cannot cancel one
  started by the MT6835's pin. Either way the bridge stays off until power-off, and the
  board's record is void.
- At the end, after an error, a crash or Ctrl-C it sends "off".
- It stops when the drive reports a fault or stops reporting. It never clears faults.

This is not an emergency stop. Keep the supply's switch in reach.

## Records

A record belongs to one board with one motor. `new` and `angle` ask for the serial
number on the motor each time and show all values before writing. The file is not on
the board until someone puts it into the flash at 0x0801F800 with the debug probe.

After `calibrate` that is needed twice: the board refuses to start until it has the
file again, then `angle` finds the mounting, and the result goes into the flash.

A motor file has all of these, in any order. **It does not belong in this
repository.** The numbers here are made up:

```
pole_pairs = 7
resistance_ohm = 0.1             # phase to star point
inductance_h = 1e-4
flux_wb = 0.01
current_bandwidth_rad_s = 3000
current_slew_a_s = 20000
speed_trip_rad_s = 400           # at the motor
hold_current_a = 5               # amplitude, for any length of time
peak_current_a = 20
peak_time_s = 3                  # from cold
```
