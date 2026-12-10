//! A closed output pipe ends a command quietly, as for other command-line
//! tools (`simulancer validate model.yaml | head`), instead of a panic.

#![cfg(unix)]

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_simulancer");

#[test]
fn a_closed_pipe_ends_the_command_quietly() {
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/conveyor-line.yaml");
    let mut child = Command::new(BIN)
        .arg("validate")
        .arg(&model)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Close the reading end before the command writes, as `head` does once it
    // has its lines.
    drop(child.stdout.take());
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    child.wait().unwrap();
    assert!(!stderr.contains("panicked"), "stderr: {stderr}");
    assert!(!stderr.contains("Broken pipe"), "stderr: {stderr}");
}
