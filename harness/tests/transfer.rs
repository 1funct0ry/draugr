//! The step that writes on one connection and reads on another.

use std::time::Duration;

use draugr_harness::{Failure, Runner, Test};

fn run(steps: &str) -> Result<(), (usize, Failure)> {
    let test: Test =
        toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test");
    Runner::new("/bin/cat", Duration::from_secs(2)).run(&test)
}

const PAIR: &str = r#"{ do = "listen", id = "l", port = "{port4}" },
   { do = "connect", conn = "c", port = "{port4}" },
   { do = "accept", conn = "s", on = "l" }"#;

#[test]
fn moves_more_than_the_socket_buffers_hold() {
    let result = run(&format!(
        r#"{PAIR},
           {{ do = "transfer", from = "c", to = "s", data = "abcd", repeat = 2000000, delay_ms = 100 }}"#
    ));
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn reports_bytes_that_never_arrive() {
    // Read from the sending side, where nothing comes back.
    let result = run(&format!(
        r#"{PAIR},
           {{ do = "transfer", from = "c", to = "c", data = "abcd" }}"#
    ));
    assert!(
        matches!(result, Err((4, Failure::Mismatch { .. }))),
        "{result:?}"
    );
}
