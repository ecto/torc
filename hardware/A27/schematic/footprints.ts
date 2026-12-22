// Writes the four footprints that were missing, from the makers' drawings, into ../Muni.pretty: node footprints.ts
// All seen from the parts side, counting anti-clockwise. Pin 1 is top left, on the oscillator bottom left. Millimetres, y down.
// The old A27_* lands in hardware/source/torc_a27c.rs are turned differently. These have their own names on purpose.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

type Pad = { n: number; x: number; y: number; w: number; h: number };
type Part = { name: string; source: string; body: [number, number]; pads: Pad[]; pin1: boolean; centre?: boolean };
const range = (n: number) => [...Array(n).keys()];

// ST DS12589 Rev 6, figure 50: pads 1.20 x 0.30, pitch 0.50, 7.30 between opposite rows, 9.70 overall.
const lqfp = range(48).map((i): Pad => {
  const at = (7.3 + 1.2) / 2, along = -2.75 + 0.5 * (i % 12), n = i + 1;
  return [{ n, x: -at, y: along, w: 1.2, h: 0.3 }, { n, x: along, y: at, w: 0.3, h: 1.2 }, { n, x: at, y: -along, w: 1.2, h: 0.3 }, { n, x: -along, y: -at, w: 0.3, h: 1.2 }][Math.floor(i / 12)];
});

// MagnTek MT6826S data sheet 1.1, section 14. No land is given, so it follows from the leads:
// outer end 0.30 beyond the longest lead (E max 6.55), inner end 0.30 inside the longest foot (E min 6.25, L max 0.70).
const outer = 6.55 / 2 + 0.3, inner = 6.25 / 2 - 0.7 - 0.3;
const tssop = range(16).map((i): Pad => {
  const left = i < 8, along = -2.275 + 0.65 * (left ? i : 15 - i);
  return { n: i + 1, x: (left ? -1 : 1) * (outer + inner) / 2, y: along, w: outer - inner, h: 0.4 };
});

// SCTF 3C series, "Solder pad layout": pads 1.2 x 0.95, 2.2 and 1.75 between centres. Pin 1 is bottom left, as in the maker's top view.
const osc = [[-1, 1], [1, 1], [1, -1], [-1, -1]].map(([x, y], i): Pad => ({ n: i + 1, x: x * 1.1, y: y * 0.875, w: 1.2, h: 0.95 }));

// cjiang FNR4030S, recommended land: a 1.9 between pads, b 1.1 wide, c 3.7 long.
const coil = [-1, 1].map((s, i): Pad => ({ n: i + 1, x: s * (1.9 + 1.1) / 2, y: 0, w: 1.1, h: 3.7 }));

export const parts: Part[] = [
  { name: "A30_LQFP48_ST", source: "ST DS12589 Rev 6 figure 50", body: [7, 7], pads: lqfp, pin1: true },
  { name: "A30_TSSOP16_MT6826S", source: "MagnTek MT6826S 1.1 section 14, land derived. Sensor in the package centre, +/-0.05", body: [4.4, 5], pads: tssop, pin1: true, centre: true },
  { name: "A30_OSC3225_SCTF", source: "SCTF 3C series solder pad layout", body: [3.2, 2.5], pads: osc, pin1: true },
  { name: "A30_FNR4030S", source: "cjiang FNR series recommended land pattern", body: [4, 4], pads: coil, pin1: false },
];

const f = (v: number) => String(+v.toFixed(4));
const line = (layer: string, x1: number, y1: number, x2: number, y2: number, width: number) =>
  `  (fp_line (start ${f(x1)} ${f(y1)}) (end ${f(x2)} ${f(y2)}) (stroke (width ${width}) (type solid)) (layer "${layer}"))`;
const box = (layer: string, x: number, y: number, width: number) =>
  [line(layer, -x, -y, x, -y, width), line(layer, x, -y, x, y, width), line(layer, x, y, -x, y, width), line(layer, -x, y, -x, -y, width)];
const text = (kind: string, value: string, y: number, layer: string) =>
  `  (property "${kind}" "${value}" (at 0 ${f(y)} 0) (layer "${layer}") (effects (font (size 0.8 0.8) (thickness 0.12))))`;
const dot = (layer: string, x: number, y: number, r: number) =>
  `  (fp_circle (center ${f(x)} ${f(y)}) (end ${f(x + r)} ${f(y)}) (stroke (width 0.1) (type solid)) (fill yes) (layer "${layer}"))`;

export const write = ({ name, source, body: [bw, bh], pads, pin1, centre }: Part) => {
  const reach = (axis: "x" | "y", size: "w" | "h", body: number) => Math.max(body / 2, ...pads.map(p => Math.abs(p[axis]) + p[size] / 2));
  const cx = Math.ceil((reach("x", "w", bw) + 0.25) * 20) / 20, cy = Math.ceil((reach("y", "h", bh) + 0.25) * 20) / 20;
  // pin 1 dot on the silkscreen: outside pad 1, on its free side
  const p = pads[0], side = Math.sign(p.y) || -1, mark = pin1 ? [dot("F.SilkS", p.x, p.y + side * (p.h / 2 + 0.35), 0.12), dot("F.Fab", Math.sign(p.x) * (bw / 2 - 0.5), side * (bh / 2 - 0.5), 0.2)] : [];
  return [`(footprint "${name}" (version 20240108) (generator "footprints.ts") (layer "F.Cu")`, `  (descr "${source}")`, "  (attr smd)",
    text("Reference", "REF**", -cy - 0.7, "F.SilkS"), text("Value", name, cy + 0.7, "F.Fab"),
    ...box("F.Fab", bw / 2, bh / 2, 0.1), ...box("F.CrtYd", cx, cy, 0.05), ...mark,
    ...(centre ? [line("F.Fab", -0.5, 0, 0.5, 0, 0.1), line("F.Fab", 0, -0.5, 0, 0.5, 0.1)] : []),
    ...pads.map(q => `  (pad "${q.n}" smd rect (at ${f(q.x)} ${f(q.y)}) (size ${f(q.w)} ${f(q.h)}) (layers "F.Cu" "F.Mask" "F.Paste"))`), ")", ""].join("\n");
};
for (const part of parts) writeFileSync(join(import.meta.dirname, "../Muni.pretty", `${part.name}.kicad_mod`), write(part));
