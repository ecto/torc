// Freeze detector: when does each timer trip?   node freeze.ts
// Exact RC formula with worst-case corners, not SPICE. Values come from netlist.csv, so run check.ts first.
import { readFileSync } from "node:fs";
import { join } from "node:path";

const value = Object.fromEntries(readFileSync(join(import.meta.dirname, "netlist.csv"), "utf8").trim().split("\n").map(l => l.split(",").slice(0, 2)));
const si = (ref: string) => { const m = value[ref].match(/^([\d.]+)([kMnpu]?)/)!; return Number(m[1]) * ({ k: 1e3, M: 1e6, u: 1e-6, n: 1e-9, p: 1e-12 }[m[2]] ?? 1); };
const V3 = [3.25, 3.3, 3.35];
const [top, bottom] = [si("RTR1"), si("RTR2")];
type Corner = { v3: number; r: number; c: number; skew: number; offset: number; ohm: number; stray: number; leak: number; from: number };

// us from the input going high until the comparator sees the threshold
function trip(rt: number, ct: number, k: Corner) {
  const high = k.v3 * (10e3 / (10e3 + k.ohm)) ;                       // U1's pin against its 10k pulldown
  const r = rt * k.r + k.ohm, c = ct * k.c + k.stray, end = high + k.leak * r;
  const ref = k.v3 * bottom * (1 - k.skew) / (top * (1 + k.skew) + bottom * (1 - k.skew)) + k.offset;
  return 1e6 * r * c * Math.log((end - k.from) / (end - ref));
}
const corners = (from: number[]): Corner[] => {
  let all: Partial<Corner>[] = [{}];
  const vary = (key: keyof Corner, list: number[]) => { all = all.flatMap(k => list.map(x => ({ ...k, [key]: x }))); };
  vary("v3", V3);
  vary("r", [0.98, 1.02]);                                               // 1 % plus 100 ppm/K over 100 K
  vary("c", [0.947, 1.053]);                                             // 5 % plus 30 ppm/K over 100 K
  vary("skew", [-0.02, 0.02]);                                           // both threshold resistors the wrong way, temperature included
  vary("offset", [-4e-3, 4e-3]);                                         // TLV9024: 2 mV over temperature, doubled for noise
  vary("ohm", [0, 50]);                                                  // U1's output: 0.4 V at 8 mA
  vary("stray", [5e-12, 25e-12]);                                        // comparator 3 pF, diode, tracks (estimate)
  vary("leak", [-1e-7, 1e-7]);                                           // BAS416 and comparator (estimate, above the data sheet)
  vary("from", from);
  return all as Corner[];
};
const span = (l: string, from: number[]) => { const t = corners(from).map(k => trip(si(`RT${l}`), si(`CT${l}`), k)); return [Math.min(...t), Math.max(...t)]; };
const nominal: Corner = { v3: 3.3, r: 1, c: 1, skew: 0, offset: 0, ohm: 0, stray: 10e-12, leak: 0, from: 0 };

let bad = false;
for (const l of ["A", "B", "C"]) {
  const empty = span(l, [0, 0.02]), running = span(l, [0, 0.8]);         // 0.8 V: what the diode leaves behind, cold, right after a pulse
  console.log(`${l}: nominal ${trip(si(`RT${l}`), si(`CT${l}`), nominal).toFixed(1)} us, empty ${empty.map(x => x.toFixed(1)).join(" to ")} us, running ${running.map(x => x.toFixed(1)).join(" to ")} us`);
  bad ||= empty[0] < 55 || empty[1] > 73;                                // window for the start test, PROTECTION.md
}
const tau = si("RTA") * 1.02 * (si("CTA") * 1.053 + 25e-12);
console.log(`empty means below 20 mV: ${(1e6 * tau * Math.log(0.8 / 0.02)).toFixed(0)} us with the input low, after the diode stops at 0.8 V`);
process.exit(bad ? 1 : 0);
