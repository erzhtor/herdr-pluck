use crate::model::PaneId;
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Deserialize;
use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const FRAME_TIMEOUT: Duration = Duration::from_secs(1);

/// One line of `herdr terminal session observe` output.
#[derive(Debug, Deserialize)]
struct ObservedFrame {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    full: bool,
    #[serde(default)]
    bytes: String,
}

/// Captures one read-only ANSI frame of a pane. Unlike `pane.read`, it includes OSC 8 links.
pub(crate) fn capture_frame(pane: &PaneId, cols: u16, rows: u16) -> Result<String> {
    let herdr = std::env::var_os("HERDR_BIN_PATH").unwrap_or_else(|| OsString::from("herdr"));
    let mut child = Command::new(herdr)
        .args(["terminal", "session", "observe", &pane.0])
        .args(["--cols", &cols.to_string(), "--rows", &rows.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("failed to start herdr terminal session observe")?;
    let stdout = child.stdout.take().context("observer has no stdout")?;

    // The observer streams until it is killed, so only its first line is awaited.
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        let read = BufReader::new(stdout).read_line(&mut line);
        let _ = sender.send(read.map(|_| line));
    });
    let line = receiver.recv_timeout(FRAME_TIMEOUT);
    let _ = child.kill();
    let _ = child.wait();

    decode_frame(&line.context("timed out waiting for a pane frame")??)
}

fn decode_frame(line: &str) -> Result<String> {
    let frame: ObservedFrame = serde_json::from_str(line).context("invalid pane frame")?;
    if frame.kind != "terminal.frame" || !frame.full {
        bail!("expected a full terminal.frame, got {}", frame.kind);
    }
    let bytes = STANDARD
        .decode(frame.bytes)
        .context("invalid pane frame encoding")?;
    String::from_utf8(bytes).context("pane frame is not UTF-8")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_full_frames_and_rejects_other_lines() {
        let line = r#"{"type":"terminal.frame","full":true,"bytes":"G1sxOzFIaGk=","seq":1}"#;
        assert_eq!(decode_frame(line).unwrap(), "\x1b[1;1Hhi");
        assert!(decode_frame(&line.replace("true", "false")).is_err());
        assert!(decode_frame(r#"{"type":"terminal.closed"}"#).is_err());
        assert!(decode_frame("").is_err());
    }
}
