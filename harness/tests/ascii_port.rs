//! `{port_ascii}` in `hex` payloads, and a reset counting as closed.
#![cfg(unix)]

use std::time::Duration;

use draugr_harness::{Runner, Test};

fn run(steps: &str) {
    let test: Test =
        toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test");
    Runner::new("/bin/sh", Duration::from_secs(5))
        .run(&test)
        .unwrap_or_else(|(step, failure)| panic!("step {step}: {failure}"));
}

#[test]
fn a_port_as_decimal_digits_in_hex() {
    run(
        r#"{ do = "write_file", path = "a", hex = "{port_ascii} 2c {port2_ascii}" },
           { do = "expect_file", path = "a", content = "{port},{port2}" }"#,
    );
}

#[test]
fn a_reset_is_a_closed_connection() {
    // Closing with unread bytes makes the system reset the connection.
    run(r#"{ do = "listen", id = "l" },
           { do = "connect", conn = "a" },
           { do = "accept", conn = "b", on = "l" },
           { do = "send", conn = "a", data = "unread" },
           { do = "pause", ms = 100 },
           { do = "close", conn = "b" },
           { do = "expect_eof", conn = "a" }"#);
}
