//! Steps for scripted handshakes: a saved header value, a digest of it, and
//! bytes sent under a key the program chose.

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
fn hashes_the_text_saved_after_a_marker() {
    // SHA-1 of "abc", in base64.
    let result = run(&format!(
        r#"{PAIR},
           {{ do = "send", conn = "c", data = "Key: ab\r\n" }},
           {{ do = "expect_line", conn = "s", after = "Key: ", save = "k" }},
           {{ do = "send_sha1", conn = "s", saved = "k", append = "c", before = "<", after = ">" }},
           {{ do = "expect", conn = "c", data = "<qZk+NkcGgWq6PiVxeFDCbJzQ2J0=>" }}"#
    ));
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn refuses_a_value_seen_before() {
    let result = run(&format!(
        r#"{PAIR},
           {{ do = "send", conn = "c", data = "Key: a\r\nKey: a\r\n" }},
           {{ do = "expect_line", conn = "s", after = "Key: ", save = "k" }},
           {{ do = "expect_line", conn = "s", after = "Key: ", differs_from = "k" }}"#
    ));
    assert!(
        matches!(result, Err((6, Failure::Mismatch { .. }))),
        "{result:?}"
    );
}

#[test]
fn takes_the_key_off_the_bytes_after_it() {
    // "hi" under the key 01 02 03 04.
    let result = run(&format!(
        r#"{PAIR},
           {{ do = "send", conn = "c", hex = "81 82 01 02 03 04 69 6b" }},
           {{ do = "expect_masked", conn = "s", head = "81 82", data = "hi" }}"#
    ));
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn reports_wrong_bytes_and_a_reused_key() {
    let wrong = run(&format!(
        r#"{PAIR},
           {{ do = "send", conn = "c", hex = "81 82 00 00 00 00 68 68" }},
           {{ do = "expect_masked", conn = "s", head = "81 82", data = "hi" }}"#
    ));
    assert!(
        matches!(wrong, Err((5, Failure::Mismatch { .. }))),
        "{wrong:?}"
    );
    let reused = run(&format!(
        r#"{PAIR},
           {{ do = "send", conn = "c", hex = "81 80 01 02 03 04 81 80 01 02 03 04" }},
           {{ do = "expect_masked", conn = "s", head = "81 80", data = "", save = "k" }},
           {{ do = "expect_masked", conn = "s", head = "81 80", data = "", differs_from = "k" }}"#
    ));
    assert!(
        matches!(reused, Err((6, Failure::Mismatch { .. }))),
        "{reused:?}"
    );
}
