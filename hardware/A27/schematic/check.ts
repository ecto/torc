// Builds and checks the 30 A schematic: node check.ts   (VCAD=path of the vcad binary, if it is not in the PATH)
// Writes torc30.kicad_sym, torc-a27-30a.kicad_sch and netlist.csv. Exits 1 if any check fails.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { symbols } from "./symbols.ts";

const dir = import.meta.dirname, name = join(dir, "torc-a27-30a");
type Pin = { number: string; name: string; type: string };
const pinsOf = Object.fromEntries(Object.entries(symbols).map(([kind, list]) =>
  [kind, list.split(" ").map((p): Pin => { const [number, name, type] = p.split(":"); return { number, name, type }; })]));

// ---- symbol library
const words: Record<string, string> = { P: "passive", I: "input", O: "output", B: "bidirectional", C: "open_collector", W: "power_in", Q: "power_out", N: "no_connect", T: "tri_state" };
const font = "(effects (font (size 1.27 1.27)))";
const symbol = ([kind, pins]: [string, Pin[]]) => {
  const left = Math.ceil(pins.length / 2), w = pins.length > 5 ? 12.7 : 5.08, h = left * 1.27 + 1.27;
  const line = (p: Pin, i: number) => {
    const onLeft = i < left, y = h - 2.54 - 2.54 * (onLeft ? i : pins.length - 1 - i);
    return `\t\t\t(pin ${words[p.type]} line (at ${onLeft ? -w - 2.54 : w + 2.54} ${y.toFixed(2)} ${onLeft ? 0 : 180}) (length 2.54) (name "${p.name}" ${font}) (number "${p.number}" ${font}))`;
  };
  const property = (key: string, value: string, y: number) => `\t\t(property "${key}" "${value}" (at 0 ${y.toFixed(2)} 0) ${font})`;
  return [`\t(symbol "${kind}"`, "\t\t(pin_names (offset 1.016))", "\t\t(exclude_from_sim no) (in_bom yes) (on_board yes)",
    property("Reference", "REF", h + 1.27), property("Value", kind, -h - 1.27),
    `\t\t(symbol "${kind}_0_1" (rectangle (start ${-w} ${h.toFixed(2)}) (end ${w} ${(-h).toFixed(2)}) (stroke (width 0.254) (type solid)) (fill (type background))))`,
    `\t\t(symbol "${kind}_1_1"`, ...pins.map(line), "\t\t)", "\t)"].join("\n");
};
writeFileSync(join(dir, "torc30.kicad_sym"), `(kicad_symbol_lib (version 20241209) (generator "check.ts")\n${Object.entries(pinsOf).map(symbol).join("\n")}\n)\n`);

// ---- export
const vcad = (...args: string[]) => execFileSync(process.env.VCAD ?? "vcad", args, { env: { ...process.env, VCAD_KICAD_SYMBOLS: dir }, encoding: "utf8" });
const doc = join(mkdtempSync(join(tmpdir(), "torc30-")), "sheet.vcad");
process.stdout.write(vcad("export", `${name}.loon`, `${name}.kicad_sch`));
vcad("export", `${name}.loon`, doc);
const sheet = JSON.parse(readFileSync(doc, "utf8")).schematic;
type Part = { ref: string; value: string; footprintId: string; properties: { lib_id: string } };
const parts: Part[] = sheet.components, nets: Record<string, string[]> = sheet.nets;

// ---- checks
const faults: string[] = [];
const fail = (ok: boolean, text: string) => { if (!ok) faults.push(text); };
const kindOf = Object.fromEntries(parts.map(p => [p.ref, p.properties.lib_id.split(":")[1]]));
const value = Object.fromEntries(parts.map(p => [p.ref, p.value]));
fail(new Set(parts.map(p => p.ref)).size === parts.length, "a reference is used twice");

const netOf: Record<string, string> = {};
const pinAt = (pin: string) => { const i = pin.lastIndexOf("."); return pinsOf[kindOf[pin.slice(0, i)]]?.find(q => q.number === pin.slice(i + 1)); };
for (const [net, pins] of Object.entries(nets)) for (const pin of pins) {
  fail(!(pin in netOf), `${pin} is on ${netOf[pin]} and on ${net}`);
  netOf[pin] = net;
  fail(!!pinAt(pin), `${pin} does not exist`);
}
const open = parts.flatMap(p => pinsOf[kindOf[p.ref]].filter(q => !(`${p.ref}.${q.number}` in netOf)).map(q => ({ pin: `${p.ref}.${q.number}`, q })));
// The output of the unused comparator may stay open: open drain.
const mayBeOpen = new Set(["UC3.13"]);
for (const { pin, q } of open) fail(q.type === "N" || mayBeOpen.has(pin), `${pin} (${q.name}) is not connected`);
for (const [pin, net] of Object.entries(netOf)) fail(pinAt(pin)?.type !== "N", `${pin} must stay open, but is on ${net}`);
for (const [net, pins] of Object.entries(nets)) {
  fail(pins.length > 1, `${net} has one pin: ${pins}`);
  const drivers = pins.filter(pin => "OQ".includes(pinAt(pin)?.type ?? "?"));
  fail(drivers.length <= 1, `${net} has ${drivers.length} drivers: ${drivers}`);
}

// ---- trip levels and polarity, from the drawn values and the drawn comparator inputs
const ohms = (ref: string) => { const m = value[ref].match(/^([\d.]+)(R|k|m)?/)!; return Number(m[1]) * ({ k: 1e3, m: 1e-3 }[m[2]] ?? 1); };
const V3 = 3.3, mid = V3 / 2;
const ladder = (top: string, middle: string, bottom: string) => { const i = V3 / (ohms(top) + ohms(middle) + ohms(bottom)); return [i * (ohms(middle) + ohms(bottom)), i * ohms(bottom)]; };
const [HI, LO] = ladder("RL1", "RL2", "RL3"), [SHI, SLO] = ladder("RL4", "RL5", "RL6");
const LTH = V3 * ohms("RL8") / (ohms("RL7") + ohms("RL8")), TREF = V3 * ohms("RTR2") / (ohms("RTR1") + ohms("RTR2"));
const OVT = V3 * ohms("ROV2") / (ohms("ROV1") + ohms("ROV2")), busGain = ohms("R8") / (ohms("R6") + ohms("R7") + ohms("R8"));
const phaseGain = 10 * ohms("RPA"), lowGain = 20 * ohms("R20"); // V per A
// phase: current into the motor. down: current from the bridge to ground through the low-side shunt. timer: V on the freeze capacitors. vm: bus. pin: nets that U1 drives.
const tripped = (phase: number[], down: number[], timer: number[], vm = 50.4, pin: Record<string, number> = {}) => {
  // DRV8353 equation 3: SOx falls for current to ground
  const [IA, IB, IC] = phase.map(a => mid + a * phaseGain), [LA, LB, LC] = down.map(a => mid - a * lowGain), [TA, TB, TC] = timer;
  const volt: Record<string, number> = { V3, GND: 0, HI, LO, SHI, SLO, LTH, TREF, OVT, BUS_MON: vm * busGain, IA, IB, IC, SUM: (IA + IB + IC) / 3, LA, LB, LC, TA, TB, TC, ...pin };
  const channels = [["4", "2", "16"], ["6", "5", "15"], ["8", "7", "14"], ["11", "9", "13"]];
  return ["UC1", "UC2", "UC3", "UC4"].flatMap(u => channels.filter(([p, n, out]) => netOf[`${u}.${out}`] === "TRIPn" && volt[netOf[`${u}.${p}`]] < volt[netOf[`${u}.${n}`]]).map(c => `${u}.${c[2]}`));
};
const zero = [0, 0, 0], one = (i: number, a: number) => zero.map((_, k) => (k === i ? a : 0));
fail(tripped(zero, zero, zero).length === 0, "trips at zero current");
fail(tripped([30, -15, -15], [-30, 15, 15], [2.2, 0, 0]).length === 0, "trips in normal running at 30 A");
for (const i of [0, 1, 2]) {
  for (const s of [1, -1]) {
    const balanced = one(i, s * 37).map((a, k) => (k === (i + 1) % 3 ? -s * 37 : a));
    fail(tripped(balanced, zero, zero).length > 0, `no trip at ${s * 37} A in phase ${i}`);
    fail(tripped(one(i, s * 9), zero, zero).length === 1, `no sum trip at ${s * 9} A in phase ${i}`);
  }
  fail(tripped(zero, one(i, 56), zero).length === 1, `no low-side trip at 56 A to ground in leg ${i}`);
  fail(tripped(zero, one(i, -56), zero).length === 0, `low-side trip for current out of ground in leg ${i}`);
  fail(tripped(zero, zero, one(i, 2.5)).length === 1, `no freeze trip in leg ${i}`);
}
fail(tripped(zero, [mid / lowGain, mid / lowGain, mid / lowGain], zero).length === 3, "U2 asleep: expected all three low-side trips");

const sumPull = mid * (ohms("RS2") / 3) / (ohms("RS2") / 3 + ohms("RST")); // PB10 at 3.3 V or 0 V, through RST
// start test: each phase and sum channel must trip on its own when U1 drives its line, and the amplifier must not be overloaded
([["IA", V3, "UC1.16"], ["IA", 0, "UC1.15"], ["IB", V3, "UC1.14"], ["IB", 0, "UC1.13"], ["IC", V3, "UC2.16"], ["IC", 0, "UC2.15"], ["SUM", mid + sumPull, "UC2.14"], ["SUM", mid - sumPull, "UC2.13"]] as [string, number, string][]).forEach(([net, to, want]) => {
  const got = tripped(zero, zero, zero, 50.4, { [net]: to }).join();
  fail(got === want, `start test: ${net} at ${to.toFixed(2)} V trips ${got || "nothing"}, not ${want}`);
  fail(Object.keys(netOf).some(k => k.startsWith("U1.") && netOf[k] === (net === "SUM" ? "SUMT" : net)), `${net} does not reach U1`);
});
// freeze detector at start: U1 drives AH, BH, CH ahead of UG1; the timer alone must trip, each on its own output
[["A", "UC3.16", "U1.32"], ["B", "UC3.15", "U1.31"], ["C", "UC3.14", "U1.30"]].forEach(([l, want, pin]) => {
  const got = tripped(zero, zero, zero, 50.4, { [`T${l}`]: V3 }).join();
  fail(got === want, `start test: ${l}H high trips ${got || "nothing"}, not ${want}`);
  fail(netOf[pin] === `${l}H`, `${pin} does not drive ${l}H`);
});
for (const l of ["A", "B", "C"]) fail(ohms(`RO${l}`) >= 500, `RO${l}: U1 cannot push ${l} against the amplifier`);
// 1.7 %: 3.3 V +/-1.5 %, resistors. 59.3 V is the highest level of a working system.
for (const vm of [24, 59.3 * 1.017]) fail(tripped(zero, zero, zero, vm).length === 0, `overvoltage trip already at ${vm.toFixed(1)} V`);
fail(tripped(zero, zero, zero, 63.3 / 1.017).join() === "UC4.13", "no overvoltage trip at 63.3 V");

// ---- start of U6: only after INP has let Q7 on, and EN6 never more than 0.3 V above VF
const zi = 1.1 * (ohms("RE6") + ohms("RE7") + ohms("RE8") + ohms("RE9")) / ohms("RE9"), inpThen = zi * ohms("RI2") / (ohms("RI1") + ohms("RI2"));
fail(inpThen > 2, `U6 can start at INP ${inpThen.toFixed(2)} V, Q7 may need 2.0 V`);
const enAbove = 0.95 * ohms("RE9") / (ohms("RE8") + ohms("RE9")); // DE6 at 1.3 mA, cold
fail(enAbove < 0.3, `EN6 up to ${enAbove.toFixed(2)} V above a collapsed VF`);

// ---- wiring that the levels above cannot see: each leg end to end, and the input's short-circuit cut-off
const wired = (ref: string, ...want: string[]) => want.forEach((net, i) => fail(netOf[`${ref}.${i + 1}`] === net, `${ref}.${i + 1} is on ${netOf[`${ref}.${i + 1}`]}, not ${net}`));
[["A", "U", "1", "2", "0"], ["B", "V", "3", "4", "1"], ["C", "W", "5", "6", "2"]].forEach(([l, ph, high, low, shunt]) => {
  wired(`Q${high}`, ph, ph, ph, `GH${l}`, "VM"); wired(`Q${low}`, `S${l}`, `S${l}`, `S${l}`, `GL${l}`, ph);
  wired(`R2${shunt}`, `S${l}`, "GND", `SP${l}`, `SN${l}`); wired(`RP${l}`, ph, `M${ph}`, `KP${l}`, `KN${l}`); wired(`PH_${ph}`, `M${ph}`);
  wired(`UP${l}`, `KN${l}`, "GND", "GND", "GND", `O${l}`, "V3", "V3", `KP${l}`);
  wired(`RO${l}`, `O${l}`, `I${l}`); wired(`CO${l}`, `I${l}`, "GND"); wired(`RLF${l}`, `SO${l}`, `L${l}`); wired(`CLF${l}`, `L${l}`, "GND");
  wired(`RT${l}`, `${l}H`, `T${l}`); wired(`CT${l}`, `T${l}`, "GND"); wired(`RD${l}`, `T${l}`, `TD${l}`); wired(`DT${l}`, `${l}H`, `TD${l}`);
});
["A", "B", "C"].forEach(l => wired(`RSL${l}`, `L${l}`, "GND"));
// latch: CLR from TRIPn wins, ENABLE is not involved, and both reset lines rest low
wired("ULAT", "TRIP_CLK", "TRIP_ARM", "LATp", "GND", "LATn", "TRIPn", "V3", "V3"); wired("RCK", "TRIP_CLK", "GND"); wired("RARM", "TRIP_ARM", "GND"); wired("QNF", "LATp", "GND", "nFAULT");
for (const u of ["UG1", "UG2"]) for (const [a, b, y] of [["1", "2", "3"], ["4", "5", "6"], ["9", "10", "8"]])
  fail(netOf[`${u}.${b}`] === "LATn" && netOf[`${u}.${y}`] === `${netOf[`${u}.${a}`]}g`, `${u} gate ${y} is wired wrong`);
wired("RE6", "ZI", "ENC"); wired("CE6", "ENC", "GND"); wired("RE7", "ENC", "ENM"); wired("DE6", "VF", "ENM"); wired("RE8", "ENM", "EN6"); wired("RE9", "EN6", "GND");
// joint sensor: nothing of it on the motor encoder's bus, and every wire that leaves the board goes through its resistor or diode
wired("DJ", "JVA", "BUS5"); wired("RJ", "JVA", "JV"); wired("RJS", "JCSX", "JCS"); wired("RJC", "JCLKX", "JCLK"); wired("RJD", "JDOX", "JDO"); wired("RJI", "JDIX", "JDI"); wired("UJ", "JCS", "GND", "JCLK", "JDO", "V3", "JDI");
for (const [net, pins] of [["JCSX", "JPS.1 RJS.1"], ["JCLKX", "JPC.1 RJC.1"], ["JDOX", "JPD.1 RJD.1"], ["JV", "JP5.1 RJ.2"], ["JCS", "RJS.2 U1.3 UJ.1"], ["JCLK", "RJC.2 U1.40 UJ.3"], ["JDO", "RJD.2 U1.41 UJ.4"], ["JDIX", "JPI.1 RJI.1"], ["JDI", "RJI.2 U1.4 UJ.6"]])
  fail([...(nets[net] ?? [])].sort().join(" ") === pins, `${net} connects ${nets[net]}, expected ${pins}`);
wired("RV3", "V3", "GND");
{ // 60 V on all four joint sensor wires and the winding sensor's wire (same bundle), no chip counted: V3 must stay below 3.6 V, tolerances the wrong way
  const load = ["RL1 RL2 RL3", "RL4 RL5 RL6", "RL7 RL8", "ROV1 ROV2", "RTR1 RTR2", "RV3"].reduce((s, l) => s + 1 / l.split(" ").reduce((r, x) => r + ohms(x), 0), 0) / 1.01;
  const feed = ["RJS", "RJC", "RJD", "RJI"].reduce((s, r) => s + 1 / (0.99 * ohms(r)), 1 / (0.99 * ohms("RW1")) + 1 / (0.99 * ohms("RW2"))), v3 = 59.4 * feed / (feed + load);
  fail(v3 < 3.6, `60 V on the five sensor wires lifts V3 to ${v3.toFixed(2)} V`);
}
for (const d of ["DVM", "DVM2"]) { wired(d, "VM", "GND"); fail(value[d] === "5.0SMDJ54A", `${d} is ${value[d]}, both bus clamps must be the same part`); }
wired("RVF", "VM", "VMF"); wired("QF", "VFB", "VF", "VMF"); wired("CVF", "VF", "GND"); wired("R6", "VM", "BUS_MID"); wired("R7", "BUS_MID", "BUS_MON"); wired("R8", "BUS_MON", "GND");
wired("RS2", "OA", "SUM"); wired("RS3", "OB", "SUM"); wired("RS4", "OC", "SUM"); wired("RST", "SUMT", "SUM");
wired("RS1", "VBUS48", "VBUSF"); wired("RISCP", "VBUS48", "ISCP"); wired("RSET", "VBUS48", "CSP");

// ---- against the fit check: same parts, except the listed ones
const fit = new Set(readFileSync(join(dir, "../placement/phase-sensing-fit.csv"), "utf8").trim().split("\n").slice(1).map(l => l.split(",")[0]).filter(r => !/^SCREW/.test(r)));
const refs = parts.map(p => p.ref), added = refs.filter(r => !fit.has(r)), gone = [...fit].filter(r => !refs.includes(r));

// ---- netlist and report
const quote = (s: string) => (/[",]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s);
const rows = parts.flatMap(p => pinsOf[kindOf[p.ref]].map(q => [p.ref, p.value, p.footprintId, q.number, q.name, netOf[`${p.ref}.${q.number}`] ?? "(open)"].map(quote).join(",")));
writeFileSync(join(dir, "netlist.csv"), `ref,value,footprint,pin,pin name,net\n${rows.join("\n")}\n`);
const count = (text: string, part: string) => text.split(part).length - 1, sch = readFileSync(`${name}.kicad_sch`, "utf8");
fail(count(sch, "(global_label ") === Object.keys(netOf).length, `kicad_sch has ${count(sch, "(global_label ")} labels for ${Object.keys(netOf).length} connected pins`);
console.log(`${parts.length} parts, ${Object.keys(nets).length} nets, ${Object.keys(netOf).length} connected pins, ${open.length} open on purpose`);
console.log(`phase trip +/-${((HI - mid) / phaseGain).toFixed(1)} A, sum +/-${((SHI - mid) * 3 / phaseGain).toFixed(1)} A, low side ${((mid - LTH) / lowGain).toFixed(1)} A to ground (${LTH.toFixed(3)} V), freeze ${(TREF / V3).toFixed(3)} of 3.3 V, overvoltage ${(OVT / busGain).toFixed(1)} V, INP ${inpThen.toFixed(2)} V when U6 can start first`);
console.log(`not in the fit check: ${added.join(" ") || "none"}`);
console.log(`in the fit check, not drawn: ${gone.join(" ") || "none"}`);
faults.forEach(f => console.error("FAIL", f));
console.log(faults.length ? `${faults.length} checks failed` : "all checks pass");
process.exit(faults.length ? 1 : 0);
