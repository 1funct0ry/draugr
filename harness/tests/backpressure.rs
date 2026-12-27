//! The steps that write until a peer holds back, then read it all back.

use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use draugr_harness::{Failure, Runner, Test};

fn run(steps: &str) -> Result<(), (usize, Failure)> {
    let test: Test =
        toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test");
    Runner::new("/bin/cat", Duration::from_secs(5)).run(&test)
}

const PAIR: &str = r#"{ do = "listen", id = "l", port = "{port4}" },
   { do = "connect", conn = "c", port = "{port4}" },
   { do = "accept", conn = "s", on = "l" }"#;

#[test]
fn drains_what_an_echoing_peer_sends_back() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("address").port();
    let echo = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accept");
        // Copying blocks while nobody reads, which is the stall `fill` waits for.
        std::io::copy(&mut &stream, &mut &stream).expect("echo");
    });
    let result = run(&format!(
        r#"{{ do = "connect", conn = "c", port = "{port}" }},
           {{ do = "fill", conn = "c", data = "abcde", limit = 67108864, ms = 300 }},
           {{ do = "drain", conn = "c" }},
           {{ do = "shutdown_write", conn = "c" }},
           {{ do = "expect_eof", conn = "c" }}"#
    ));
    assert!(result.is_ok(), "{result:?}");
    echo.join().expect("echo thread");
}

#[test]
fn fails_when_the_limit_is_accepted() {
    let result = run(&format!(
        r#"{PAIR},
           {{ do = "fill", conn = "c", data = "abcde", limit = 1024, ms = 300 }}"#
    ));
    assert!(
        matches!(result, Err((4, Failure::Mismatch { .. }))),
        "{result:?}"
    );
}

#[test]
fn drain_needs_every_byte() {
    // Nothing echoes on this pair, so nothing comes back to `c`.
    let result = run(&format!(
        r#"{PAIR},
           {{ do = "fill", conn = "c", data = "abcde", limit = 67108864, ms = 300 }},
           {{ do = "shutdown_write", conn = "s" }},
           {{ do = "drain", conn = "c" }}"#
    ));
    assert!(
        matches!(result, Err((6, Failure::Mismatch { .. }))),
        "{result:?}"
    );
}
