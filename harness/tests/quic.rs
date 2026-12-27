//! The QUIC steps, played against each other inside the harness.

use std::time::Duration;

use draugr_harness::{Failure, Runner, Test};

fn run(steps: &str) -> Result<(), (usize, Failure)> {
    let test: Test =
        toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test");
    Runner::new("true", Duration::from_secs(10)).run(&test)
}

const PAIR: &str = r#"{ do = "make_ca", id = "ca", path = "ca.pem" },
   { do = "make_cert", ca = "ca", names = ["quic.test"], cert = "s.pem", key = "s.key" },
   { do = "quic_listen", id = "l", cert = "s.pem", key = "s.key", alpn = ["t"] }"#;

/// Connects `c` to the listener; the server side is `s`. The handshake
/// completes on the listener's own task, so connecting first does not block.
const BOTH: &str = r#"{ do = "quic_connect", conn = "c", tls = { ca = "ca.pem", name = "quic.test", alpn = ["t"] } },
   { do = "quic_accept", conn = "s", on = "l" }"#;

#[test]
fn carries_a_stream_and_follows_a_move() {
    let result = run(&format!(
        r#"{PAIR}, {BOTH},
           {{ do = "quic_open", conn = "c", stream = "a" }},
           {{ do = "quic_send", stream = "a", data = "ping", finish = true }},
           {{ do = "quic_accept_stream", conn = "s", stream = "b" }},
           {{ do = "quic_expect", stream = "b", data = "ping" }},
           {{ do = "quic_expect_fin", stream = "b" }},
           {{ do = "quic_rebind", conn = "c" }},
           {{ do = "quic_expect_rebound", conn = "s" }},
           {{ do = "quic_reset", stream = "b", code = 7 }},
           {{ do = "quic_expect_reset", stream = "a", code = 7 }},
           {{ do = "quic_close", conn = "c", code = 3 }},
           {{ do = "quic_expect_close", conn = "s", code = 3 }}"#
    ));
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn reports_wrong_data_and_a_failed_handshake() {
    let wrong = run(&format!(
        r#"{PAIR}, {BOTH},
           {{ do = "quic_open", conn = "c", stream = "a" }},
           {{ do = "quic_send", stream = "a", data = "ping", finish = true }},
           {{ do = "quic_accept_stream", conn = "s", stream = "b" }},
           {{ do = "quic_expect", stream = "b", data = "pong" }}"#
    ));
    assert!(
        matches!(wrong, Err((9, Failure::Mismatch { .. }))),
        "{wrong:?}"
    );
    let refused = run(&format!(
        r#"{PAIR},
           {{ do = "quic_connect", conn = "c", tls = {{ ca = "ca.pem", name = "other.test", alpn = ["t"], fails = "certificate" }} }}"#
    ));
    assert!(refused.is_ok(), "{refused:?}");
}
