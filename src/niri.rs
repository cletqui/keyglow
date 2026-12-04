use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

pub struct Follower {
    pub stream: UnixStream,
    pub pending: Vec<u8>,
}

pub fn connect() -> Option<Follower> {
    let path = std::env::var_os("NIRI_SOCKET")?;
    let mut stream = UnixStream::connect(path).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_millis(500)))
        .ok()?;
    stream.write_all(b"\"EventStream\"\n").ok()?;
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut reply = String::new();
    reader.read_line(&mut reply).ok()?;
    if !reply.contains("Ok") {
        return None;
    }
    let pending = reader.buffer().to_vec();
    stream.set_read_timeout(None).ok()?;
    stream.set_nonblocking(true).ok()?;
    Some(Follower { stream, pending })
}

fn request(body: &[u8]) -> Option<String> {
    let path = std::env::var_os("NIRI_SOCKET")?;
    let mut stream = UnixStream::connect(path).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_millis(300)))
        .ok()?;
    stream.write_all(body).ok()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    Some(line)
}

pub fn focused_output() -> Option<String> {
    output_name(&request(b"\"FocusedOutput\"\n")?)
}

pub fn output_name(reply: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(reply).ok()?;
    value
        .pointer("/Ok/FocusedOutput/name")
        .and_then(|n| n.as_str())
        .map(String::from)
}

pub fn is_focus_event(line: &str) -> bool {
    line.starts_with("{\"WorkspaceActivated\"") || line.starts_with("{\"WindowFocusChanged\"")
}

pub fn layout_index(line: &str) -> Option<u32> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    if let Some(idx) = value.pointer("/KeyboardLayoutSwitched/idx") {
        return idx.as_u64().map(|i| i as u32);
    }
    value
        .pointer("/KeyboardLayoutsChanged/keyboard_layouts/current_idx")
        .and_then(|i| i.as_u64())
        .map(|i| i as u32)
}

pub fn drain_lines(pending: &mut Vec<u8>) -> Vec<String> {
    let mut lines = Vec::new();
    while let Some(pos) = pending.iter().position(|b| *b == b'\n') {
        let line: Vec<u8> = pending.drain(..=pos).collect();
        lines.push(String::from_utf8_lossy(&line).trim().to_string());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_switch_and_initial_events() {
        assert_eq!(
            layout_index(r#"{"KeyboardLayoutSwitched":{"idx":2}}"#),
            Some(2)
        );
        let changed = r#"{"KeyboardLayoutsChanged":{"keyboard_layouts":{"names":["a","b"],"current_idx":1}}}"#;
        assert_eq!(layout_index(changed), Some(1));
        assert_eq!(layout_index(r#"{"WindowFocusChanged":{"id":3}}"#), None);
        assert_eq!(layout_index("not json"), None);
    }

    #[test]
    fn parses_focused_output_reply() {
        let reply = r#"{"Ok":{"FocusedOutput":{"name":"DP-3","make":"x"}}}"#;
        assert_eq!(output_name(reply), Some("DP-3".to_string()));
        assert_eq!(output_name(r#"{"Ok":{"FocusedOutput":null}}"#), None);
    }

    #[test]
    fn recognises_focus_events() {
        assert!(is_focus_event(
            r#"{"WorkspaceActivated":{"id":1,"focused":true}}"#
        ));
        assert!(is_focus_event(r#"{"WindowFocusChanged":{"id":null}}"#));
        assert!(!is_focus_event(r#"{"KeyboardLayoutSwitched":{"idx":0}}"#));
    }

    #[test]
    fn splits_complete_lines_only() {
        let mut pending = b"one\ntwo\npart".to_vec();
        assert_eq!(
            drain_lines(&mut pending),
            vec!["one".to_string(), "two".to_string()]
        );
        assert_eq!(pending, b"part");
    }
}
