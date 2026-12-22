// Start at low bus voltage: does the board come up, or does U6 load VM before Q7 closes?   node start.ts
// Simple time model, not SPICE. Q7 closes a fixed time after INP, then VM follows the bus.
type Circuit = { name: string; ratio: number; tau: number; from: "INP" | "ZI" };
const inp = 36 / 136;                                    // RI1, RI2: INP against the Zener's lower end
const Rs = 110e3, Ra = 20e3, Rb = 100e3, Rc = 38.3e3, sum = Rs + Ra + Rb + Rc; // RE6, RE7, RE8, RE9
const circuits: Circuit[] = [
  { name: "018ec02", ratio: 1, tau: 100e3 * 470e-9, from: "INP" },
  { name: "now", ratio: Rc / sum, tau: (Rs * (sum - Rs) / sum) * 470e-9, from: "ZI" },
];
const Q7_DELAY = 20e-3;                                  // gate through RPU and C35 (estimate)
// skew: all divider resistors the wrong way, so EN gets more and INP less than calculated
function run(c: Circuit, skew: number, bus: number, cap: number, zener: number, inpHigh: number, enOn: number, enOff: number, watts: number) {
  let vm = 0, en = 0, on = false, closing = -1, starts = 0, t = 0, low = 99; const dt = 20e-6;
  for (; t < 6; t += dt) {
    const zi = Math.max(0, vm - zener), vInp = Math.min(12, zi * inp * (1 - 0.73 * skew));
    en += ((c.from === "INP" ? vInp * c.ratio : zi * c.ratio * (1 + 1.7 * skew)) - en) * dt / c.tau;
    if (!on && en > enOn) { on = true; starts++; if (starts === 1) low = vm; }
    if (on && (en < enOff || vm < 6)) on = false;
    if (vInp > inpHigh && closing < 0) closing = t;
    if (vInp < inpHigh - 0.4) closing = -1;
    if (closing >= 0 && t - closing > Q7_DELAY) return { ok: starts <= 1, t, starts, vm };
    vm = Math.max(0, vm + ((bus - vm) / 2000 - (on ? watts / Math.max(vm, 4) : 0) - zi / 136e3 - vm / 250e3) * dt / cap);
  }
  return { ok: false, t, starts, vm };
}
let failed = false;
for (const c of circuits) for (const bus of [28, 30, 36, 50.4]) {
  let bad = 0, all = 0, worst = 0, hang = "";
  for (const cap of [120e-6, 200e-6, 280e-6]) for (const z of [13.8, 15, 16.3]) for (const ih of [1.2, 1.6, 2]) for (const e of [1.1, 1.227, 1.36]) for (const w of [0.25, 0.5]) for (const off of [0.85, 1.15]) for (const skew of [0, 0.01]) {
    if (off >= e) continue;
    const r = run(c, skew, bus, cap, z, ih, e, off, w); all++;
    if (!r.ok) { bad++; hang ||= `VM ${r.vm.toFixed(0)} V, U6 started ${r.starts}x`; } else worst = Math.max(worst, r.t);
  }
  console.log(`${c.name.padEnd(8)} ${bus} V: ${bad} of ${all} corners fail${hang && ` (first: ${hang})`}, slowest good start ${worst.toFixed(2)} s`);
  if (c.name === "now" && bus >= 36 && bad) failed = true;
}
process.exit(failed ? 1 : 0);
