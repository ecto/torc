//! The real program at a question.
#![cfg(target_os = "linux")]

use std::fs;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Values from the README, made up. Answers up to the given text, then Ctrl-C.
fn interrupted_after(answers: &str, name: &str) {
    let dir = std::env::temp_dir().join(format!("torc-bench-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let readme = include_str!("../README.md");
    let start = readme.find("pole_pairs = ").unwrap();
    let end = start + readme[start..].find("```").unwrap();
    fs::write(dir.join("motor"), &readme[start..end]).unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_torc-bench"))
        .args(["new", "record", "--motor", "motor", "--chip", "1-2-3", "--bus-scale", "1"])
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Kept open, or the program would see the end of its input instead.
    let mut keyboard = child.stdin.take().unwrap();
    keyboard.write_all(answers.as_bytes()).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(child.try_wait().unwrap().is_none(), "waits at the question");

    unsafe { libc::kill(child.id() as i32, libc::SIGINT) };
    let sent = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if sent.elapsed() > Duration::from_secs(3) {
            child.kill().unwrap();
            panic!("Ctrl-C did nothing");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!child.wait().unwrap().success());
    let mut said = String::new();
    child.stderr.take().unwrap().read_to_string(&mut said).unwrap();
    assert_eq!(said.trim(), "interrupted");
    assert!(!dir.join("record").exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn ctrl_c_quits_at_the_first_question() {
    interrupted_after("", "first");
}

#[test]
fn ctrl_c_quits_at_a_later_question_with_half_an_answer() {
    interrupted_after("M-001\nye", "later");
}
