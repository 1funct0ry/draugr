//! `udp_recv` text checks, against a system tool that sends one datagram.
#![cfg(unix)]

use std::time::Duration;

use draugr_harness::{Runner, Test};

fn run(steps: &str) -> Result<(), String> {
    let test: Test =
        toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test");
    Runner::new("/bin/sh", Duration::from_secs(5))
        .run(&test)
        .map_err(|(step, failure)| format!("step {step}: {failure}"))
}

const SEND: &str = r#"
  { do = "udp_bind", sock = "s" },
  { do = "spawn", id = "c", args = ["-c", "printf 'VIA: branch=abc;x\r\n' | nc -u -w1 127.0.0.1 {port}"] },
"#;

#[test]
fn captured_text_is_substituted() {
    let steps = format!(
        r#"{SEND}
  {{ do = "udp_recv", sock = "s", save = "a", prefix = "VIA:", contains = ["branch="], lacks = ["nope"], capture = [{{ name = "b", after = "branch=", until = ";" }}] }},
  {{ do = "udp_send", sock = "s", data = "{{$b}}" }},
  {{ do = "write_file", path = "x", content = "" }},
"#
    );
    run(&steps).unwrap();
}

#[test]
fn missing_text_fails() {
    let steps = format!(
        r#"{SEND}
  {{ do = "udp_recv", sock = "s", save = "a", contains = ["absent"] }},
"#
    );
    assert!(run(&steps).unwrap_err().contains("text missing"));
}
