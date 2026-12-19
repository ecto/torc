//! A2.5 placement study (flipped board in rana-60c, see A24/a25-concept.md). Placement and nets only; no copper.
//! Starts from torc_a24_place.rs. Changes: J1 becomes three phase sockets on the front (rana side) at the old
//! J1 pins; J4/J5 become right-angle XT30PW(2+2) on the rear (cap side), mating face at the rim; the MA730
//! moves to the front; brake parts are added as PLACEHOLDER bodies; silkscreen art is dropped for this pass.
//!
//!   rustc -O torc_a25_place.rs -o torc_a25_place        (std only)
//!   torc_a25_place A25 < A23/torc.loon
//!
//! Writes A25/place.loon (parts and nets, no copper; torc_a24_route.rs adds the copper), the new footprints in A24/Muni.pretty and A24/place.txt (fit report).
//! Exits non-zero if any body overlaps another or leaves the board without being allowed to.
//!
//! Micro-Fit lands (43045-0600 right-angle, 43045-0612 vertical) are copied from KiCad's generated
//! Connector_Molex library footprints, not from a Molex drawing that was read: 1.5 pads, 1.02 drill,
//! 3.0 pitch, a 3.0 mm peg hole on the right-angle part and two 1.02 pegs on the vertical one.
//! Bodies are the library's fabrication outline. Check against Molex SD-43045 before a build.
//! Lands drawn from drawings that were read: CSSK0612 (A 2.30, B 1.00, C 0.80, L 0.70,
//! F 0.40). Everything marked PLACEHOLDER is a body outline with no pads: the part is not
//! chosen and no land is claimed.
use std::fmt::Write as _;
use std::io::Read;

const CX: f64 = 30.0;
const CY: f64 = 30.0;
const R: f64 = 28.5;
/// Four holes off the 45 degree lines: rana's lead port and the bulk capacitors want those.
const HOLES: [(f64, f64); 4] = [(8.8, 18.7), (51.2, 18.7), (8.8, 41.3), (51.2, 41.3)];
const HOLE_D: f64 = 2.8;
const HEAD_R: f64 = 2.5;
const GAP: f64 = 0.1;
const EDGE: f64 = 0.3;

#[derive(Clone, Copy, PartialEq)]
enum Side {
    F,
    B,
}
use Side::*;

/// Body outline relative to the footprint origin: x0, y0, x1, y1. `round` is a can.
struct Kind {
    name: &'static str,
    b: [f64; 4],
    round: bool,
}
const KINDS: &[Kind] = &[
    Kind { name: "A1_UFQFPN48_trial_U1", b: [-3.87, -3.87, 3.87, 3.87], round: false },
    Kind { name: "A1_WQFN40_trial_U2", b: [-3.35, -3.35, 3.35, 3.35], round: false },
    Kind { name: "A1_QFN16_trial_U3", b: [-1.9, -1.9, 1.9, 1.9], round: false },
    Kind { name: "A1_0603_C1", b: [-1.2, -0.45, 1.2, 0.45], round: false },
    Kind { name: "A1_0603_C5", b: [-1.2, -0.45, 1.2, 0.45], round: false },
    Kind { name: "A1_0603_R3", b: [-0.45, -1.2, 0.45, 1.2], round: false },
    Kind { name: "A1_0805_C2", b: [-1.52, -0.625, 1.52, 0.625], round: false },
    Kind { name: "A1_0805_C20", b: [-0.625, -1.52, 0.625, 1.52], round: false },
    Kind { name: "A1_1210_trial", b: [-2.2, -1.35, 2.2, 1.35], round: false },
    Kind { name: "A1_Bulk_trial_C30", b: [-4.0, -4.0, 4.0, 4.0], round: true },
    Kind { name: "A1_OR_trial", b: [-1.65, -0.55, 1.65, 0.55], round: false },
    Kind { name: "A1_SOT23-5_trial_U5", b: [-1.75, -1.3, 1.75, 1.3], round: false },
    Kind { name: "A1_SOT23-8_trial_U4", b: [-1.905, -1.15, 1.905, 1.15], round: false },
    Kind { name: "A1_TVS_trial", b: [-3.6, -1.2, 3.6, 1.2], round: false },
    Kind { name: "A1_TDSON8_merged_trial_Q1", b: [-2.6, -2.805, 2.6, 3.17], round: false },
    Kind { name: "A23_USB4105", b: [-4.47, -7.93, 4.47, 0.0], round: false },
    // Vertical 2x3 for the rear face: origin on pin 1, pegs toward the rim. The box is as it lands on
    // the board (vcad flips Y for the rear); the footprint file carries it unflipped.
    Kind { name: "A24_MF3_2x3_VB", b: [-3.575, -6.3, 9.575, 2.47], round: false },
    // Right-angle 2x3, mating face to -x (L) or +x (R); body runs to the back of the rear pin row.
    Kind { name: "A24_MF3_2x3_L", b: [-8.92, -9.575, 3.75, 3.575], round: false },
    Kind { name: "A24_MF3_2x3_R", b: [-3.75, -3.575, 8.92, 9.575], round: false },
    Kind { name: "A24_CSSK0612_L", b: [-1.75, -1.35, 1.75, 1.35], round: false },
    Kind { name: "A24_CSSK0612_R", b: [-1.75, -1.35, 1.75, 1.35], round: false },
    Kind { name: "A24_TP15", b: [-0.75, -0.75, 0.75, 0.75], round: false },
    Kind { name: "A24_PH_button", b: [-1.5, -2.0, 1.5, 2.0], round: false },
    Kind { name: "A24_SOT23_6_ST", b: [-1.9, -1.55, 1.9, 1.55], round: false },
    Kind { name: "A24_SOT23_8_DDF", b: [-1.9, -1.3, 1.9, 1.3], round: false },
    Kind { name: "A24_SOP4", b: [-2.2, -3.7, 2.2, 3.7], round: false },
    Kind { name: "A24_JST_SH6", b: [-4.4, -2.8, 4.4, 2.8], round: false },
    Kind { name: "A24_SOD123", b: [-1.8, -0.85, 1.8, 0.85], round: false },
    Kind { name: "A24_SMA", b: [-3.0, -1.6, 3.0, 1.6], round: false },
    Kind { name: "A24_TDSON8_R180", b: [-2.6, -3.17, 2.6, 2.805], round: false },
    Kind { name: "A24_SOT23_6", b: [-1.9, -1.55, 1.9, 1.55], round: false },
    Kind { name: "A24_SK6805_EC15", b: [-0.75, -0.75, 0.75, 0.75], round: false },
    Kind { name: "A24_WE_MAPI3015", b: [-1.7, -1.7, 1.7, 1.7], round: false },
    Kind { name: "A24_WS_TASU", b: [-3.4, -1.75, 3.4, 1.75], round: false },
    // Phase sockets: three Mill-Max 0301-1-15-01-47-14-10-0 receptacles (15 A at 30 C rise, 1.676 mm mounting hole,
    // per the Mill-Max listing; its pin range is not checked). 3.5 pitch keeps 0.9 mm between 2.6 pads for 60 V phases.
    Kind { name: "A25_PHASE3", b: [-4.9, -1.4, 4.9, 1.4], round: false },
    // XT30PW(2+2)-M, right angle, from the Amass drawing (installation recommendation): power holes 2x 1.90 at 5.00
    // on the line x = 0; the two 0.60 square signal pins 3.85 past the second, set back 1.23 and 3.23 toward the
    // mating face, which is 11.73 from the hole line. Body 12.53 deep, 15.50 long, 5.20 tall. Origin midway between
    // the power holes; L mates toward -x, R is L turned 180 degrees.
    Kind { name: "A25_XT30PW_L", b: [-11.73, -6.0, 0.8, 9.5], round: false },
    Kind { name: "A25_XT30PW_R", b: [-0.8, -9.5, 11.73, 6.0], round: false },
    // Brake: bodies only, parts not chosen.
    // Bourns PWR163 (DPAK style), from the Bourns REV. 11/12 drawing and recommended pad layout: backplate pad
    // 7.87 x 8.51 (insulated, thermal only), 1.78 gap, two 1.62 x 3.81 lead pads at 5.08. Origin on the backplate pad.
    Kind { name: "A25_PWR163", b: [-4.07, -4.26, 4.07, 9.85], round: false },
    // Same part turned 90 degrees, leads to the west, for the east-rim spot (Cam, 2026-12-18).
    Kind { name: "A25_PWR163_R90", b: [-9.85, -4.07, 4.26, 4.07], round: false },
];

/// (ref, value, footprint, side, x, y, may overhang the rim)
const SWAP: &[(&str, &str)] = &[("R1.1", "R1.2"), ("R2.1", "R2.2"), ("R4.1", "R4.2"), ("U1.26", "U1.28"), ("U1.30", "U1.32"), ("R10.1", "R10.2"),
    // Diodes: pin 1 is the cathode, as on the onsemi SOD-123 and Vishay SMA drawings. A1 had pin 1 as
    // the anode; the nets keep their places and the pad numbers change.
    ("D2.1", "D2.2"), ("D3.1", "D3.2"), ("D4.1", "D4.2")];
type Part = (&'static str, &'static str, &'static str, Side, f64, f64, bool);
const HS: f64 = 13.3;
const LS: f64 = 20.05;
const SH: f64 = 24.85;
const PARTS: &[Part] = &[
    // Phase sockets, front, at A2.4 J1 pin positions. W, V, U left to right in the top view.
    ("J1", "3x Mill-Max 0301-1-15-01-47-14-10-0", "A25_PHASE3", F, 30.0, 6.0, false),
    // Half bridges, 10 mm pitch. U right, V centre, W left, as A2.3.
    ("Q1", "BSC035N10NS5", "A1_TDSON8_merged_trial_Q1", F, 40.0, HS, false),
    ("Q2", "BSC035N10NS5", "A1_TDSON8_merged_trial_Q1", F, 40.0, LS, false),
    ("Q3", "BSC035N10NS5", "A1_TDSON8_merged_trial_Q1", F, 30.0, HS, false),
    ("Q4", "BSC035N10NS5", "A1_TDSON8_merged_trial_Q1", F, 30.0, LS, false),
    ("Q5", "BSC035N10NS5", "A1_TDSON8_merged_trial_Q1", F, 20.0, HS, false),
    ("Q6", "BSC035N10NS5", "A1_TDSON8_merged_trial_Q1", F, 20.0, LS, false),
    ("R20", "2m CSSK0612FT2L00", "A24_CSSK0612_R", F, 40.0, SH, false),
    ("R21", "2m CSSK0612FT2L00", "A24_CSSK0612_L", F, 30.0, SH, false),
    ("R22", "2m CSSK0612FT2L00", "A24_CSSK0612_R", F, 20.0, SH, false),
    ("C20", "100n 100V", "A1_0805_C20", F, 36.2, 14.0, false),
    ("C21", "100n 100V", "A1_0805_C20", F, 33.85, 14.0, false),
    ("C22", "100n 100V", "A1_0805_C20", F, 23.85, 14.0, false),
    ("R9", "10k", "A1_0603_C5", F, 41.3, 30.7, false),
    ("R10", "NTC10k", "A1_0603_C5", F, 41.3, 29.1, false),
    // Bus + CAN, 9 and 3 o'clock. J5 is J4 turned 180 degrees about the board centre, same pinout:
    // 3 and 6 bus, 2 and 5 ground, 1 CAN_H, 4 CAN_L. A straight cable chains the ports.
    ("J4", "XT30PW(2+2)-M", "A25_XT30PW_L", B, 13.23, 28.5, true),
    ("J5", "XT30PW(2+2)-M", "A25_XT30PW_R", B, 46.77, 31.5, true),
    // Gate driver, kept off the encoder axis so its thermal vias miss the MA732 lands.
    ("U2", "DRV8353FS", "A1_WQFN40_trial_U2", F, 22.75, 31.0, false),
    ("C2", "47n 100V", "A1_0805_C2", F, 28.4, 35.15, false),
    ("C3", "1u 25V", "A1_0805_C2", F, 33.6, 30.0, false),
    ("C4", "100n 100V", "A1_0805_C2", F, 30.2, 32.7, false),
    ("C5", "1u 25V", "A1_0603_C5", F, 25.1, 37.75, false),
    ("C6", "1u 10V", "A1_0603_C5", F, 25.1, 36.5, false),
    ("C7", "100n", "A1_0603_C5", F, 16.9, 28.4, false),
    ("R1", "10k", "A1_0603_C5", F, 16.9, 31.0, false),
    ("R2", "4k7", "A1_0603_C5", F, 16.9, 32.3, false),
    ("R4", "10k", "A1_0603_C5", F, 16.9, 33.6, false),
    // Bus monitor divider.
    ("R6", "120k", "A1_0603_C5", F, 34.2, 27.3, false),
    ("R7", "120k", "A1_0603_C5", F, 36.9, 27.3, false),
    ("R8", "10k", "A1_0603_C5", F, 39.6, 27.3, false),
    ("C14", "2n2", "A1_0603_C5", F, 42.3, 27.3, false),
    // MCU and its decoupling.
    ("U1", "STM32G473CEU6", "A1_UFQFPN48_trial_U1", F, 30.0, 42.35, false),
    ("C8", "100n", "A1_0603_C5", F, 36.65, 45.95, false),
    ("C9", "100n", "A1_0603_C5", F, 21.75, 43.85, false),
    ("C10", "100n", "A1_0603_C5", F, 21.75, 42.35, false),
    ("C11", "1u", "A1_0603_C5", F, 21.75, 40.8, false),
    ("C12", "4u7", "A1_0805_C2", F, 23.8, 46.55, false),
    ("C13", "100n", "A1_0603_C5", F, 37.45, 42.0, false),
    ("R3", "10k", "A1_0603_R3", F, 15.4, 35.6, false),
    ("R5", "10k", "A1_0603_C5", F, 36.85, 39.7, false),
    ("R15", "10k BOOT0 pull-down", "A1_0603_C5", F, 33.4, 47.3, false),
    // CAN.
    ("U4", "TCAN3413", "A1_SOT23-8_trial_U4", F, 41.2, 35.6, false),
    ("C24", "100n", "A1_0603_C5", F, 41.2, 33.3, false),
    ("R12", "120R", "A1_0603_R3", B, 21.3, 46.2, false),
    ("R26", "430R", "A1_0603_C5", B, 21.1, 41.8, false),
    ("R19", "100k TERM_EN pull-down", "A1_0603_C5", B, 21.1, 43.6, false),
    ("U8", "AQY212GS", "A24_SOP4", B, 17.6, 44.0, false),
    // 3.3 V and supply OR.
    ("U5", "TLV75733PDBVR", "A1_SOT23-5_trial_U5", F, 17.2, 43.0, false),
    ("C25", "4u7", "A1_0805_C2", F, 13.6, 43.0, false),
    ("C26", "4u7", "A1_0805_C2", F, 17.2, 40.7, false),
    ("D2", "MBR0540T1G", "A24_SOD123", F, 13.2, 40.0, false),
    ("D3", "MBR0540T1G", "A24_SOD123", F, 13.2, 45.2, false),
    // 5 V buck from the switched bus.
    ("U6", "LMR51606YDBVR", "A24_SOT23_6", F, 41.0, 40.2, false),
    ("L1", "10u 74438335100", "A24_WE_MAPI3015", F, 45.6, 40.6, false),
    ("C36", "10u 25V", "A1_0805_C2", F, 45.6, 43.6, false),
    ("C37", "100n", "A1_0603_C5", F, 41.0, 42.6, false),
    ("R23", "118k", "A1_0603_C5", F, 41.2, 44.0, false),
    ("R24", "22k1", "A1_0603_C5", F, 38.5, 44.0, false),
    ("C38", "2u2 100V", "A1_1210_trial", F, 50.1, 45.5, false),
    // USB, 6 o'clock.
    ("J6", "USB4105-GF-A", "A23_USB4105", F, 30.0, 58.17, true),
    ("R13", "5k1", "A1_0603_C5", F, 26.6, 48.6, false),
    ("R14", "5k1", "A1_0603_C5", F, 33.4, 48.6, false),
    ("D5", "USBLC6-2SC6", "A24_SOT23_6_ST", B, 30.0, 49.2, false),
    ("D6", "IN-PI15TAT5R5G5B", "A24_SK6805_EC15", F, 20.3, 54.9, false),
    ("C39", "100n", "A1_0603_C5", F, 17.95, 54.19, false),
    ("D7", "MBR0540T1G, LED supply ~4.3 V", "A24_SOD123", F, 11.5, 47.6, false),
    // Bus protection: back-to-back FETs, common source, between the chain bus and VM.
    ("Q8", "BSC035N10NS5", "A1_TDSON8_merged_trial_Q1", F, 45.67, 11.62, false),
    ("Q7", "BSC035N10NS5", "A24_TDSON8_R180", F, 45.8, 19.1, false),
    ("U7", "LM74502DDFR", "A24_SOT23_8_DDF", F, 50.6, 14.6, false),
    ("C35", "100n 100V Cdvdt", "A1_0603_C1", B, 47.4, 13.3, false),
    ("R18", "100R", "A1_0603_C1", B, 47.4, 14.6, false),
    ("C34", "220n 25V", "A1_0603_C1", B, 50.2, 13.3, false),
    ("R16", "10k", "A1_0603_C1", B, 50.2, 14.6, false),
    ("C33", "1u 100V", "A1_0805_C20", B, 45.2, 17.0, false),
    // OV divider: 100k over 2.05k trips at 62.2 V (58.0 to 66.4 over the threshold spread), above nerv's 55.4 V brake.
    ("R28", "100k 0.1%", "A1_0603_C1", B, 47.4, 17.65, false),
    ("R29", "2k10 0.1%", "A1_0603_C1", B, 47.4, 16.35, false),
    ("D8", "MMSZ5264BT1G 60V", "A24_SOD123", B, 37.0, 22.6, false),
    // Brake, independent of the MCU: VM over 422k/10k against the comparator's 1.242 V reference, 2.49M from
    // OUT to IN+ for hysteresis. On at 53.9 V, off at 53.0 V nominal (5 V output swing), below the LM74502
    // cutoff's 55.1 V low corner. Q9 dumps VM through R30. TLV3012 DBV pins per TI SBOS300:
    // 1 OUT, 2 V-, 3 IN+, 4 IN-, 5 REF, 6 V+. Q9 gate sees 5 V: BSC035N10NS5 is rated from 6 V (VGS(th) 2.2-3.8 V), so at 5 V its RDS(on) is not specified.
    // Brake current is about 5 A, so even tens of milliohms is under a watt: accepted for the study, check before a build.
    ("U9", "TLV3012AIDBVR", "A24_SOT23_6", F, 54.4, 37.2, false),
    ("C40", "100n", "A1_0603_R3", F, 51.85, 36.6, false),
    ("R33", "422k 1%", "A1_0603_R3", F, 49.3, 36.2, false),
    ("R34", "10k 1%", "A1_0603_R3", F, 50.5, 36.2, false),
    ("R35", "2M49", "A1_0603_R3", F, 48.0, 38.3, false),
    ("R31", "10R", "A1_0603_C5", F, 51.4, 34.4, false),
    ("R32", "100k", "A1_0603_C5", F, 56.0, 34.4, false),
    ("Q9", "BSC082N10LSG logic-level TBD", "A1_TDSON8_merged_trial_Q1", F, 54.4, 30.0, false),
    // Brake resistor, Bourns PWR163S-25-75R0F: 75 R, 25 W at 25 C case. The sheet limits operating voltage to sqrt(P R)
    // (43 V at 75 R) and overload to 1.5x that (65 V) and 1.6x rated power (40 W): at 54 V a 75 R part takes 39 W, inside
    // both. 10 R would put 290 W through it at 3.4x its voltage limit. Pulse curve: about 1 J at 1 ms, 8 J at 100 ms.
    // On the cap side, backplate pad against the aluminium cap; the rana side has no 8 x 14 mm space left.
    ("R30", "PWR163S-25-75R0F", "A25_PWR163_R90", B, 44.2, 45.8, false),
    ("D4", "SMAJ58A", "A24_SMA", F, 12.89, 12.38, false),
    ("C32", "10u 100V TBD", "A1_1210_trial", F, 13.3, 15.6, false),
    ("C30", "22u 100V", "A1_Bulk_trial_C30", F, 17.5, 49.5, false),
    ("C31", "22u 100V", "A1_Bulk_trial_C30", F, 40.0, 51.0, false),
    // Rear: encoder side, faces the motor.
    ("TP6", "BOOT0", "A24_TP15", B, 13.5, 49.3, false),
    ("U3", "MA730", "A1_QFN16_trial_U3", F, 30.0, 30.0, false),
    ("C1", "100n", "A1_0603_C1", F, 30.0, 26.85, false),
    ("TP1", "SWD V3", "A24_TP15", B, 13.5, 39.3, false),
    ("TP2", "SWDIO", "A24_TP15", B, 13.5, 41.3, false),
    ("TP3", "SWCLK", "A24_TP15", B, 13.5, 43.3, false),
    ("TP4", "NRST", "A24_TP15", B, 13.5, 45.3, false),
    ("TP5", "GND", "A24_TP15", B, 13.5, 47.3, false),
];

/// Parts of A2.3 that are gone. Their connections go with them.
const GONE: [&str; 8] = ["J2", "J3", "J7", "D1", "R11", "LOGO1", "ART", "U6"];
/// Pin moves: (net, old pin, new pin).
const MOVE: [(&str, &str, &str); 8] = [
    // Routing moves, GPIO only: ENABLE from PB10 to PC10 beside DRV_CS, and the encoder chip select from
    // PA4 to PC4, which sits between the encoder's MISO and MOSI pads as the pin does on the MCU.
    // Port names are checked against DS12288 Rev 6 of the STM32G474 48-pin table: check them before this is built.
    ("ENABLE", "U1.22", "U1.39"),
    ("ENC_CS", "U1.12", "U1.16"),
    // CAN leaves PB8-BOOT0 and PB9 for FDCAN2 on PB5 and PB6.
    ("CAN_RX", "U1.46", "U1.43"),
    ("CAN_TX", "U1.47", "U1.44"),
    // Old J1 pins 1, 2, 3 were W, V, U; PORT below fans each to its pin pair.
    ("W", "J3.1", "J1.1"),
    ("V", "J2.1", "J1.2"),
    ("U", "J1.1", "J1.3"),
    ("NRST", "J7.10", "TP4.1"),
];
const ADD: &[(&str, &str)] = &[
    ("TERM_EN", "U1.41"), ("TERM_EN", "R19.1"), ("GND", "R19.2"), ("TERM_EN", "R26.1"), ("TERM_A", "R26.2"),
    ("TERM_A", "U8.1"), ("GND", "U8.2"), ("CAN_L", "U8.3"), ("TERM_R", "U8.4"), ("TERM_R", "R12.2"),
    ("LED", "U1.45"), ("LED", "D6.1"), ("LED5", "D6.2"), ("GND", "D6.4"), ("LED5", "C39.1"), ("GND", "C39.2"),
    ("OR5", "D7.2"), ("LED5", "D7.1"), ("BOOT0", "TP6.1"),
    ("USB_DM", "D5.1"), ("USB_DM", "D5.6"), ("USB_DP", "D5.3"), ("USB_DP", "D5.4"), ("GND", "D5.2"), ("USB5", "D5.5"),
    ("BUCK_CB", "U6.1"), ("GND", "U6.2"), ("BUCK_FB", "U6.3"), ("VM", "U6.4"), ("VM", "U6.5"), ("BUCK_SW", "U6.6"),
    ("BUCK_CB", "C37.1"), ("BUCK_SW", "C37.2"), ("BUCK_SW", "L1.1"), ("BUS5", "L1.2"), ("BUS5", "C36.1"), ("GND", "C36.2"),
    ("BUS5", "R23.1"), ("BUCK_FB", "R23.2"), ("BUCK_FB", "R24.1"), ("GND", "R24.2"), ("VM", "C38.1"), ("GND", "C38.2"),
    ("VM", "Q8.5"), ("PSRC", "Q8.1"), ("PSRC", "Q8.2"), ("PSRC", "Q8.3"), ("PGATE", "Q8.4"),
    ("VBUS48", "Q7.5"), ("PSRC", "Q7.1"), ("PSRC", "Q7.2"), ("PSRC", "Q7.3"), ("PGATE", "Q7.4"),
    ("PVS", "U7.1"), ("GND", "U7.2"), ("PVCAP", "U7.4"), ("PVS", "U7.5"), ("PGATE", "U7.6"), ("OV", "U7.7"), ("PSRC", "U7.8"),
    ("PVCAP", "C34.1"), ("PVS", "C34.2"), ("PVS", "C33.1"), ("GND", "C33.2"), ("VBUS48", "R16.1"), ("PVS", "R16.2"),
    ("VBUS48", "R28.2"), ("OV", "R28.1"), ("OV", "R29.1"), ("GND", "R29.2"),
    ("GND", "D8.2"), ("PVS", "D8.1"), ("PGATE", "R18.1"), ("PDV", "R18.2"), ("PDV", "C35.2"), ("GND", "C35.1"),

    ("VM", "R33.1"), ("BRK_S", "R33.2"), ("BRK_S", "R34.1"), ("GND", "R34.2"), ("BRK_S", "R35.1"), ("BRK_O", "R35.2"),
    ("BRK_O", "U9.1"), ("GND", "U9.2"), ("BRK_S", "U9.3"), ("BRK_REF", "U9.4"), ("BRK_REF", "U9.5"), ("BUS5", "U9.6"),
    ("BUS5", "C40.1"), ("GND", "C40.2"), ("BRK_O", "R31.1"), ("BRK_G", "R31.2"), ("BRK_G", "R32.1"), ("GND", "R32.2"),
    ("GND", "Q9.1"), ("GND", "Q9.2"), ("GND", "Q9.3"), ("BRK_G", "Q9.4"), ("BRK_D", "Q9.5"),
    ("VM", "R30.2"), ("BRK_D", "R30.1"),
    ("BOOT0", "U1.46"),
    ("BOOT0", "R15.1"),
    ("GND", "R15.2"),
    ("V3", "TP1.1"),
    ("SWDIO", "TP2.1"),
    ("SWCLK", "TP3.1"),
];

fn kind(name: &str) -> &'static Kind {
    KINDS.iter().find(|k| k.name == name).unwrap_or_else(|| panic!("no body for {}", name))
}

fn th(n: &str, x: f64, y: f64, d: f64, drill: f64) -> String {
    format!("  (pad \"{n}\" thru_hole circle (at {x} {y}) (size {d} {d}) (drill {drill}) (layers \"*.Cu\" \"*.Mask\"))\n")
}
fn smd(n: &str, x: f64, y: f64, w: f64, h: f64) -> String {
    format!("  (pad \"{n}\" smd rect (at {x} {y}) (size {w} {h}) (layers \"F.Cu\" \"F.Paste\" \"F.Mask\"))\n")
}
fn footprint(name: &str, pads: &str) -> String {
    let b = kind(name).b;
    format!(
        "(footprint \"{name}\" (version 20240108) (generator \"vcad\") (layer \"F.Cu\")\n{pads}  (fp_rect (start {} {}) (end {} {}) (stroke (width 0.05) (type solid)) (fill none) (layer \"F.CrtYd\"))\n)\n",
        b[0], b[1], b[2], b[3]
    )
}

/// A footprint for a part placed on the rear. vcad mirrors Y when it places on the back, so pads and courtyard are
/// written mirrored here and land as KINDS describes them, which is what the fit check uses.
fn footprint_rear(name: &str, pads: &str) -> String {
    let b = kind(name).b;
    format!(
        "(footprint \"{name}\" (version 20240108) (generator \"vcad\") (layer \"F.Cu\")\n{pads}  (fp_rect (start {} {}) (end {} {}) (stroke (width 0.05) (type solid)) (fill none) (layer \"F.CrtYd\"))\n)\n",
        b[0], -b[3], b[2], -b[1]
    )
}

fn footprints() -> Vec<(&'static str, String)> {
    let peg = |x: f64, y: f64, d: f64| format!("  (pad \"\" np_thru_hole circle (at {x} {y}) (size {d} {d}) (drill {d}) (layers \"*.Cu\" \"*.Mask\"))\n");
    // Micro-Fit 2x3: m maps the library's (x, y) to ours. Pins 1-3 front row, 4-6 behind them.
    let mf = |m: &dyn Fn(f64, f64) -> (f64, f64)| (0..6).map(|i| { let (x, y) = m((i % 3) as f64 * 3.0, (i / 3) as f64 * 3.0); th(&(i + 1).to_string(), x, y, 1.5, 1.02) }).collect::<String>();
    // Rear part: vcad flips Y when it places on the back, so the library land is used as drawn.
    let mv = mf(&|x, y| (x, y)) + &peg(-3.0, 3.94, 1.02) + &peg(9.0, 3.94, 1.02);
    let xl = mf(&|x, y| (y, -x)) + &peg(-4.32, -3.0, 3.0);
    let xr = mf(&|x, y| (-y, x)) + &peg(4.32, 3.0, 3.0);
    // CSSK0612 land turned so current runs top to bottom. 1 FET side, 2 ground, 3 and 4 Kelvin.
    let sh = |s: f64| smd("1", -0.6 * s, -0.85, 2.3, 1.0) + &smd("2", -0.6 * s, 0.85, 2.3, 1.0) + &smd("3", 1.35 * s, -0.85, 0.8, 1.0) + &smd("4", 1.35 * s, 0.85, 0.8, 1.0);
    let tp = "  (pad \"1\" smd circle (at 0 0) (size 1.5 1.5) (layers \"F.Cu\" \"F.Mask\"))\n".to_string();
    // TI DBV0006A land (LMR51606) and ST SOT23-6L land (USBLC6-2): pins 1-3 down the left, 4-6 up the right.
    let sot6 = |x: f64, w: f64| (0..6).map(|i| { let (sx, r) = if i < 3 { (-x, i) } else { (x, 5 - i) }; smd(&(i + 1).to_string(), sx, (r as f64 - 1.0) * 0.95, w, 0.6) }).collect::<String>();
    // TI DDF0008A land (LM74502): 8 x 1.05 x 0.45, 0.65 pitch, 2.6 between columns.
    let ddf = (0..8).map(|i| { let (sx, r) = if i < 4 { (-1.3, i) } else { (1.3, 7 - i) }; smd(&(i + 1).to_string(), sx, (r as f64 - 1.5) * 0.65, 1.05, 0.45) }).collect::<String>();
    // Panasonic SOP4 pad: 0.8 x 1.2, 2.54 pitch, rows 6 apart. 1 anode, 2 cathode, 3 and 4 the switch.
    let sop4 = smd("1", -1.27, 3.0, 0.8, 1.2) + &smd("2", 1.27, 3.0, 0.8, 1.2) + &smd("3", 1.27, -3.0, 0.8, 1.2) + &smd("4", -1.27, -3.0, 0.8, 1.2);
    // SK6805-EC15 land, top view: 4 GND and 3 DOUT above, 1 DIN and 2 VDD below.
    let sk = smd("1", -0.475, 0.475, 0.55, 0.55) + &smd("2", 0.475, 0.475, 0.55, 0.55) + &smd("3", 0.475, -0.475, 0.55, 0.55) + &smd("4", -0.475, -0.475, 0.55, 0.55);
    // WE-MAPI 3015 land: two 1.3 x 3.4 pads, 0.8 apart.
    let mapi = smd("1", -1.05, 0.0, 1.3, 3.4) + &smd("2", 1.05, 0.0, 1.3, 3.4);
    // JST SM06B-SRSS-TB, side entry: 6 x 0.6 x 1.55 at 1.0 pitch, two 1.2 x 1.8 hold-downs. Drawn turned
    // 180 degrees so that on the rear (vcad flips Y) the mouth faces the rim.
    let sh6 = (0..6).map(|i| smd(&(i + 1).to_string(), 2.5 - i as f64, 2.0, 0.6, 1.55)).collect::<String>() + &smd("MP", -3.8, -1.875, 1.2, 1.8) + &smd("MP", 3.8, -1.875, 1.2, 1.8);
    // The A1 TDSON-8 land turned 180 degrees: sources up, drain down.
    let fet180 = (0..4).map(|i| smd(&(i + 1).to_string(), 1.905 - 1.27 * i as f64, -2.55, 0.74, 1.24)).collect::<String>() + &smd("5", 0.0, 0.88, 5.2, 3.85);
    // onsemi 98ASB42927B (SOD-123) recommended footprint: 0.91 x 1.22 pads, 3.27 over the outside.
    // Pin 1 cathode on +x, where A1's pad 2 sat. Band on the legend.
    let sod = smd("1", 1.18, 0.0, 0.91, 1.22) + &smd("2", -1.18, 0.0, 0.91, 1.22)
        + "  (fp_line (start 1.85 -0.75) (end 1.85 0.75) (stroke (width 0.15) (type solid)) (layer \"F.SilkS\"))\n";
    // Vishay 88390 SMA mounting pad layout: 1.68 tall, 1.88 max between pads, 5.28 over the outside,
    // so pads 1.70 wide. Pin 1 cathode on -x, where A1's pad 2 sat.
    let sma = smd("1", -1.79, 0.0, 1.70, 1.68) + &smd("2", 1.79, 0.0, 1.70, 1.68)
        + "  (fp_line (start -2.9 -1.1) (end -2.9 1.1) (stroke (width 0.15) (type solid)) (layer \"F.SilkS\"))\n";
    // A2.5 lands. PHASE3 is a placeholder; the XT30PW land is from the Amass drawing (see KINDS).
    let ph3 = th("1", -3.5, 0.0, 2.6, 1.7) + &th("2", 0.0, 0.0, 2.6, 1.7) + &th("3", 3.5, 0.0, 2.6, 1.7);
    // XT30PW: 1 VBUS48, 2 GND, 3 CAN_H, 4 CAN_L. Mating face toward the rim.
    // Y written mirrored: these sit on the rear (see footprint_rear).
    let xt = |s: f64| th("1", 0.0, 2.5 * s, 3.0, 1.9) + &th("2", 0.0, -2.5 * s, 3.0, 1.9) + &th("3", -1.23 * s, -6.35 * s, 1.6, 1.0) + &th("4", -3.23 * s, -6.35 * s, 1.6, 1.0);
    vec![
        ("A25_PHASE3", footprint("A25_PHASE3", &ph3)),
        ("A25_XT30PW_L", footprint_rear("A25_XT30PW_L", &xt(1.0))),
        ("A25_XT30PW_R", footprint_rear("A25_XT30PW_R", &xt(-1.0))),
        ("A25_PWR163", footprint_rear("A25_PWR163", &(smd("", 0.0, 0.0, 7.87, 8.51) + &smd("1", -2.54, -7.94, 1.62, 3.81) + &smd("2", 2.54, -7.94, 1.62, 3.81)))),
        ("A25_PWR163_R90", footprint_rear("A25_PWR163_R90", &(smd("", 0.0, 0.0, 8.51, 7.87) + &smd("1", -7.94, -2.54, 3.81, 1.62) + &smd("2", -7.94, 2.54, 3.81, 1.62)))),
        ("A24_MF3_2x3_VB", format!("(footprint \"A24_MF3_2x3_VB\" (version 20240108) (generator \"vcad\") (layer \"F.Cu\")\n{mv}  (fp_rect (start -3.575 -2.47) (end 9.575 6.3) (stroke (width 0.05) (type solid)) (fill none) (layer \"F.CrtYd\"))\n)\n")),
        ("A24_MF3_2x3_L", footprint("A24_MF3_2x3_L", &xl)),
        ("A24_MF3_2x3_R", footprint("A24_MF3_2x3_R", &xr)),
        ("A24_CSSK0612_L", footprint("A24_CSSK0612_L", &sh(-1.0))),
        ("A24_CSSK0612_R", footprint("A24_CSSK0612_R", &sh(1.0))),
        ("A24_TP15", footprint("A24_TP15", &tp)),
        ("A24_PH_button", footprint("A24_PH_button", "")),
        ("A24_SOT23_6", footprint("A24_SOT23_6", &sot6(1.3, 1.1))),
        ("A24_SOT23_6_ST", footprint("A24_SOT23_6_ST", &sot6(1.15, 1.2))),
        ("A24_SOT23_8_DDF", footprint("A24_SOT23_8_DDF", &ddf)),
        ("A24_SOP4", footprint("A24_SOP4", &sop4)),
        ("A24_SK6805_EC15", footprint("A24_SK6805_EC15", &sk)),
        ("A24_WE_MAPI3015", footprint("A24_WE_MAPI3015", &mapi)),
        ("A24_JST_SH6", footprint("A24_JST_SH6", &sh6)),
        ("A24_TDSON8_R180", footprint("A24_TDSON8_R180", &fet180)),
        ("A24_SOD123", footprint("A24_SOD123", &sod)),
        ("A24_SMA", footprint("A24_SMA", &sma)),
    ]
}

fn n(v: f64) -> String {
    let s = format!("{:.7}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".into() } else { s }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args().nth(1).ok_or("usage: torc_a25_place OUTDIR < A23/torc.loon")?;
    let mut a23 = String::new();
    std::io::stdin().read_to_string(&mut a23)?;
    let parts: Vec<&Part> = PARTS.iter().collect();

    // Fit: bodies against each other on the same side, the rim and the screw heads.
    let mut rep = String::new();
    let mut bad = 0;
    let rect = |p: &Part| {
        let b = kind(p.2).b;
        [p.4 + b[0], p.5 + b[1], p.4 + b[2], p.5 + b[3]]
    };
    let far = |p: &Part| {
        let r = rect(p);
        if kind(p.2).round {
            return (p.4 - CX).hypot(p.5 - CY) + 4.0;
        }
        [(r[0], r[1]), (r[2], r[1]), (r[0], r[3]), (r[2], r[3])].iter().map(|c| (c.0 - CX).hypot(c.1 - CY)).fold(0.0, f64::max)
    };
    let sep = |a: &Part, b: &Part| {
        let (p, q) = (rect(a), rect(b));
        let dx = (q[0] - p[2]).max(p[0] - q[2]).max(0.0);
        let dy = (q[1] - p[3]).max(p[1] - q[3]).max(0.0);
        let both = kind(a.2).round && kind(b.2).round;
        let one = kind(a.2).round || kind(b.2).round;
        if both {
            (a.4 - b.4).hypot(a.5 - b.5) - 8.0
        } else if one {
            let (c, o) = if kind(a.2).round { (a, q) } else { (b, p) };
            let nx = c.4.clamp(o[0], o[2]);
            let ny = c.5.clamp(o[1], o[3]);
            (c.4 - nx).hypot(c.5 - ny) - 4.0
        } else if dx == 0.0 && dy == 0.0 {
            -((p[2].min(q[2]) - p[0].max(q[0])).min(p[3].min(q[3]) - p[1].max(q[1])))
        } else {
            dx.hypot(dy)
        }
    };
    let mut tight: Vec<(f64, String)> = Vec::new();
    for (i, a) in parts.iter().enumerate() {
        let e = R - far(a);
        if !a.6 && e < EDGE {
            bad += 1;
            writeln!(rep, "FAIL rim      {:5} {:.2} mm inside the edge, needs {EDGE}", a.0, e)?;
        } else if a.6 {
            writeln!(rep, "over rim      {:5} by {:.2} mm (allowed: mating face or overhanging plug)", a.0, -e)?;
        } else if e < 0.6 {
            tight.push((e, format!("{} to rim", a.0)));
        }
        for h in HOLES {
            let r = rect(a);
            let d = if kind(a.2).round {
                (a.4 - h.0).hypot(a.5 - h.1) - 4.0
            } else {
                (h.0 - h.0.clamp(r[0], r[2])).hypot(h.1 - h.1.clamp(r[1], r[3]))
            };
            if d < HEAD_R {
                bad += 1;
                writeln!(rep, "FAIL screw    {:5} {:.2} mm from a hole centre, head keep-out {HEAD_R}", a.0, d)?;
            }
        }
        for b in parts.iter().skip(i + 1) {
            if a.3 != b.3 {
                continue;
            }
            let d = sep(a, b);
            if d < GAP {
                bad += 1;
                writeln!(rep, "FAIL overlap  {:5} {:5} {:.2} mm", a.0, b.0, d)?;
            } else if d < 0.3 {
                tight.push((d, format!("{} to {}", a.0, b.0)));
            }
        }
    }
    tight.sort_by(|a, b| a.0.total_cmp(&b.0));
    for t in &tight {
        writeln!(rep, "tight         {:.2} mm  {}", t.0, t.1)?;
    }
    // Through-hole pads of the connectors against every other body: they come through both faces.
    let mut pins: Vec<(String, f64, f64, f64)> = Vec::new();
    for (i, x) in [26.5, 30.0, 33.5].iter().enumerate() {
        pins.push((format!("J1.{}", i + 1), *x, 6.0, 1.1));
    }
    for (j, ox, oy, s) in [("J4", 13.23, 28.5, 1.0), ("J5", 46.77, 31.5, -1.0)] {
        pins.extend([(format!("{j}.1"), ox, oy - 2.5 * s, 1.5), (format!("{j}.2"), ox, oy + 2.5 * s, 1.5), (format!("{j}.3"), ox - 1.23 * s, oy + 6.35 * s, 0.8), (format!("{j}.4"), ox - 3.23 * s, oy + 6.35 * s, 0.8)]);
    }
    for p in &pins {
        let e = R - (p.1 - CX).hypot(p.2 - CY) - p.3;
        if e < EDGE {
            bad += 1;
            writeln!(rep, "FAIL pad rim  {} {:.2} mm", p.0, e)?;
        }
        for a in parts.iter().filter(|a| !p.0.starts_with(&format!("{}.", a.0))) {
            let r = rect(a);
            let d = (p.1 - p.1.clamp(r[0], r[2])).hypot(p.2 - p.2.clamp(r[1], r[3])) - p.3;
            if d < 0.2 {
                bad += 1;
                writeln!(rep, "FAIL pin {} under {} ({:.2} mm)", p.0, a.0, d)?;
            }
        }
    }
    // Orc mask, 25.2 x 21.3, wanted in the rear lower half. Reported, not placed.
    let orc = [17.4f64, 32.35, 42.6, 53.65];
    for (who, x, y, r) in [("C30 leads", 17.5f64, 49.5f64, 2.7f64), ("C31 leads", 42.5, 49.5, 2.7), ("USB pegs", 25.68, 52.0, 0.8), ("USB pegs", 34.32, 52.0, 0.8), ("U3", 30.0, 30.0, 1.9)] {
        let d = (x - x.clamp(orc[0], orc[2])).hypot(y - y.clamp(orc[1], orc[3])) - r;
        if d < 0.0 {
            writeln!(rep, "orc box       touches {who} by {:.2} mm (art not placed in this pass)", -d)?;
        }
    }
    let front = parts.iter().filter(|p| p.3 == F).count();
    writeln!(rep, "parts {} (front {}, rear {}), failures {}", parts.len(), front, parts.len() - front, bad)?;

    // Loon source.
    let mut o = String::new();
    o += "; muni / torc A2.5  |  ENGINEERING STUDY.  DO NOT FABRICATE OR POWER.\n";
    o += "; Placement study only. Stator leads plug into J1 from the rana side; bus and CAN into XT30PW J4, J5 on the cap side.\n";
    o += "; KiCad top view, Y down. Parts valued PLACEHOLDER are body outlines with no land.\n#[\n";
    o += "  [EcadBoard 0 0 60 60 0 1.6 4]\n  [EcadRules 0.15 0.15 0.55 0.25 0.5 0.5]\n";
    for h in HOLES {
        writeln!(o, "  [EcadCutoutCircle {} {} {}]", n(h.0), n(h.1), n(HOLE_D))?;
    }
    o += "\n  ; 57 mm diameter perimeter about (30, 30).\n";
    for i in 0..96 {
        let t = i as f64 / 96.0 * std::f64::consts::TAU;
        writeln!(o, "  [EcadOutlinePt {} {}]", n(CX + R * t.cos()), n(CY + R * t.sin()))?;
    }
    o += "\n";
    for (i, p) in parts.iter().enumerate() {
        writeln!(o, "  [EcadComponent \"{}\" \"{}\" \"Muni:{}\" {} {} 0]", p.0, p.1, p.2, (i % 8) * 60, (i / 8) * 80)?;
        let f = if p.3 == F { "EcadPlace" } else { "EcadPlaceBack" };
        writeln!(o, "  [{f} \"{}\" {} {} 0]", p.0, n(p.4), n(p.5))?;
    }
    o += "\n  ; Pin assignments by net, carried from A2.3 with the edits in torc_a25_place.rs.\n";
    let live = |pin: &str| parts.iter().any(|p| pin.split('.').next() == Some(p.0)) && !kind(parts.iter().find(|p| pin.split('.').next() == Some(p.0)).unwrap().2).name.contains("_PH_");
    let mut conns: Vec<(String, String)> = Vec::new();
    for l in a23.lines().filter(|l| l.trim_start().starts_with("[EcadConn")) {
        let q: Vec<&str> = l.split('"').collect();
        let (net, mut pin) = (q[1].to_string(), q[3].to_string());
        if let Some(m) = MOVE.iter().find(|m| m.0 == net && m.1 == pin) {
            pin = m.2.to_string();
        } else if GONE.iter().any(|g| pin.starts_with(&format!("{g}."))) || MOVE.iter().any(|m| m.1 == pin) {
            continue;
        }
        if net == "LED" || pin == "R12.2" {
            continue;
        }
        // Routing swaps: pull-ups turned end for end, and phases A and C exchanged at the MCU so that
        // the six PWM lines reach it without crossing (TIM1 channel 1 now drives phase C, channel 3 phase A).
        if let Some(s) = SWAP.iter().find(|s| s.0 == pin || s.1 == pin) {
            pin = if s.0 == pin { s.1 } else { s.0 }.to_string();
        }
        let net = if net == "VBUS48" && pin != "J4.1" && pin != "J5.1" { "VM".to_string() } else { net };
        // Connector pins: the old one-pin-per-net numbers fan out to the Micro-Fit pin pairs.
        let fan: Vec<String> = match pin.split_once('.') {
            Some((j @ ("J4" | "J5"), n)) => match n { "1" => vec!["1"], "2" => vec!["2"], "3" => vec!["3"], _ => vec!["4"] }.iter().map(|k| format!("{j}.{k}")).collect(),
            Some(("J1", n)) => match n { "1" => vec!["1"], "2" => vec!["2"], _ => vec!["3"] }.iter().map(|k| format!("J1.{k}")).collect(),
            _ => vec![pin.clone()],
        };
        if live(&pin) {
            conns.extend(fan.into_iter().map(|p| (net.clone(), p)));
        }
    }
    for a in ADD {
        conns.push((a.0.into(), a.1.into()));
    }
    conns.push(("GND".into(), "TP5.1".into()));
    for c in &conns {
        writeln!(o, "  [EcadConn \"{}\" \"{}\"]", c.0, c.1)?;
    }
    o += "]\n";

    std::fs::create_dir_all(format!("{dir}/Muni.pretty"))?;
    std::fs::write(format!("{dir}/place.loon"), o)?;
    for (name, body) in footprints() {
        std::fs::write(format!("{dir}/Muni.pretty/{name}.kicad_mod"), body)?;
    }
    std::fs::write(format!("{dir}/place.txt"), &rep)?;
    eprint!("{rep}");
    if bad > 0 {
        return Err(format!("{bad} placement failures").into());
    }
    Ok(())
}
