//! The pin table against the generated board.

use std::collections::BTreeMap;
use torc_a27_firmware::pins;

/// Pad number to net name for one footprint of a KiCad board file.
fn nets(board: &str, reference: &str) -> BTreeMap<u8, String> {
    let property = format!("\"Reference\" \"{reference}\"");
    let part = board
        .split("(footprint ")
        .find(|part| part.contains(&property))
        .unwrap_or_else(|| panic!("no {reference} on the board"));
    let quoted = |text: &str, key: &str| {
        let rest = &text[text.find(key)? + key.len()..];
        rest.split('"').nth(1).map(str::to_string)
    };
    part.split("(pad ")
        .skip(1)
        .filter_map(|pad| {
            let number = pad.split('"').nth(1)?.parse().ok()?;
            Some((number, quoted(pad, "(net ")?))
        })
        .collect()
}

/// Differences between the table and a board, in words.
fn differences(board: &str) -> Vec<String> {
    let nets = nets(board, "U1");
    let mut wrong: Vec<_> = pins::ALL
        .iter()
        .filter(|pin| nets.get(&pin.pad).map(String::as_str) != Some(pin.net))
        .map(|pin| format!("pad {}: table {}, board {:?}", pin.pad, pin.net, nets.get(&pin.pad)))
        .collect();
    // Signals on the board that the table does not know.
    for (pad, net) in &nets {
        let supply = ["V3", "GND", "NRST"].contains(&net.as_str());
        let known = pins::ALL.iter().any(|pin| pin.pad == *pad);
        if !supply && !known && !net.starts_with("unconnected-") {
            wrong.push(format!("pad {pad}: {net} is not in the table"));
        }
    }
    wrong
}

/// A board file with the table's own nets, except for `swap`.
fn board(swap: Option<(u8, &str)>) -> String {
    let mut text = String::from("(footprint \"X\" (property \"Reference\" \"U2\") (pad \"5\" (net 1 \"V3\")))\n(footprint \"LQFP-48\"\n(property \"Reference\" \"U1\"\n");
    for pin in pins::ALL {
        let net = swap.filter(|s| s.0 == pin.pad).map_or(pin.net, |s| s.1);
        text += &format!("(pad \"{}\" smd rect (at 1 2) (net 80 \"{net}\"))\n", pin.pad);
    }
    text + "(pad \"1\" smd rect (net 3 \"V3\"))\n(pad \"2\" smd rect (net 9 \"unconnected-(U1-PC13-Pad2)\"))\n(pad \"49\" smd rect)\n"
}

#[test]
fn the_comparison_finds_a_moved_pin() {
    assert_eq!(differences(&board(None)), [] as [String; 0]);
    assert_eq!(differences(&board(Some((29, "BL")))).len(), 1);
    let extra = board(None) + "(pad \"40\" smd rect (net 4 \"IA\"))";
    assert_eq!(differences(&extra).len(), 1);
}

/// Compare with the real board: `TORC_A27_PCB`, or the file in this repository.
#[test]
#[ignore = "A27c is not published; the committed board still has the old U1 package"]
fn pin_table_matches_the_board() {
    let path = std::env::var("TORC_A27_PCB").unwrap_or_else(|_| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../hardware/A27/torc-a27.kicad_pcb").into()
    });
    let board = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let wrong = differences(&board);
    assert!(wrong.is_empty(), "{path}:\n{}", wrong.join("\n"));
}

#[test]
fn no_pin_is_used_twice() {
    for (i, a) in pins::ALL.iter().enumerate() {
        for b in &pins::ALL[i + 1..] {
            assert!(a.pad != b.pad && a.net != b.net, "{} and {}", a.net, b.net);
            assert!((a.port, a.number) != (b.port, b.number), "{} and {}", a.net, b.net);
        }
    }
}
