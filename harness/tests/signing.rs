//! Datagram steps for signed messages: a keyed digest written before sending,
//! and a range that has to differ from an earlier datagram.

use std::time::Duration;

use draugr_harness::{Failure, Runner, Test};

fn run(steps: &str) -> Result<(), (usize, Failure)> {
    let test: Test =
        toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test");
    Runner::new("/bin/cat", Duration::from_secs(2)).run(&test)
}

const PAIR: &str = r#"{ do = "udp_bind", sock = "s", port = "{port4}" },
   { do = "udp_open", sock = "c", port = "{port4}" }"#;

#[test]
fn writes_the_hmac_at_the_offset() {
    // HMAC-MD5 of "ab" and sixteen zero bytes under the key "key".
    let result = run(&format!(
        r#"{PAIR},
           {{ do = "udp_send", sock = "c", hex = "61 62 00*16", hmac_md5 = {{ offset = 2, key = "key" }} }},
           {{ do = "udp_expect", sock = "s", hex = "61 62 79 31 4d af cf f1 19 7c bb fd 20 87 22 69 1e d5" }}"#
    ));
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn requires_a_range_to_change() {
    let same = run(&format!(
        r#"{PAIR},
           {{ do = "udp_send", sock = "c", data = "one" }},
           {{ do = "udp_recv", sock = "s", save = "a" }},
           {{ do = "udp_send", sock = "c", data = "one" }},
           {{ do = "udp_recv", sock = "s", save = "b", differs = {{ saved = "a", offset = 0, len = 3 }} }}"#
    ));
    assert!(
        matches!(same, Err((6, Failure::Mismatch { .. }))),
        "{same:?}"
    );
}
