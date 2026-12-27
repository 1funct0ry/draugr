//! Datagrams that carry a digest of their own bytes.

use std::time::Duration;

use draugr_harness::{Failure, Runner, Test};

fn run(steps: &str) -> Result<(), (usize, Failure)> {
    let test: Test =
        toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test");
    Runner::new("/bin/cat", Duration::from_secs(2)).run(&test)
}

const PAIR: &str = r#"{ do = "udp_bind", sock = "s", port = "{port4}" },
   { do = "udp_open", sock = "c", port = "{port4}" }"#;

/// HMAC-SHA1 of "what do ya want for nothing?" under "Jefe" (RFC 2202, case 2).
const SHA1: &str = "ef fc df 6a e5 eb 2f a2 d2 74 16 d5 f1 84 df 9c 25 9a 7c 79";

#[test]
fn signs_what_it_sends() {
    let result = run(&format!(
        r#"{PAIR},
           {{ do = "udp_send", sock = "c", data = "what do ya want for nothing?....................", sign = [{{ hash = "sha1", key = "Jefe", over = 28, at = 28 }}] }},
           {{ do = "udp_recv", sock = "s", save = "d", at = [{{ offset = 28, hex = "{SHA1}" }}] }}"#
    ));
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn patches_a_copy_before_hashing_and_checks_a_checksum() {
    // CRC-32 of "123456789" is cbf43926.
    let result = run(&format!(
        r#"{PAIR},
           {{ do = "udp_send", sock = "c", hex = "30 32 33 34 35 36 37 38 39 cb f4 39 26" }},
           {{ do = "udp_recv", sock = "s", save = "d", verify = [{{ hash = "crc32", over = 9, at = 9, patch = [{{ offset = 0, hex = "31" }}] }}] }}"#
    ));
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn reports_a_wrong_digest() {
    let result = run(&format!(
        r#"{PAIR},
           {{ do = "udp_send", sock = "c", hex = "31 32 33 34 35 36 37 38 39 cb f4 39 27" }},
           {{ do = "udp_recv", sock = "s", save = "d", verify = [{{ hash = "crc32", over = 9, at = 9 }}] }}"#
    ));
    assert!(
        matches!(result, Err((4, Failure::Mismatch { .. }))),
        "{result:?}"
    );
}
