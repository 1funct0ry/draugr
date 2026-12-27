//! Looking for byte strings inside a datagram.

use std::time::Duration;

use draugr_harness::{Failure, Runner, Test};

fn run(steps: &str) -> Result<(), (usize, Failure)> {
    let test: Test =
        toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test");
    Runner::new("/bin/cat", Duration::from_secs(2)).run(&test)
}

fn send_then(recv: &str) -> Result<(), (usize, Failure)> {
    run(&format!(
        r#"{{ do = "udp_bind", sock = "a" }},
           {{ do = "udp_open", sock = "b" }},
           {{ do = "udp_send", sock = "b", hex = "01 00 02 {{port_hex}} 03" }},
           {{ do = "udp_recv", sock = "a", save = "d", {recv} }}"#
    ))
}

#[test]
fn parts_are_found_in_any_order() {
    let result = send_then(r#"contains_hex = ["{port_hex} 03", "01 00"], lacks_hex = ["ff"]"#);
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn a_missing_part_is_reported() {
    let result = send_then(r#"contains_hex = ["02 00"]"#);
    assert!(
        matches!(result, Err((4, Failure::Mismatch { .. }))),
        "{result:?}"
    );
}

#[test]
fn an_unwanted_part_is_reported() {
    let result = send_then(r#"lacks_hex = ["00 02"]"#);
    assert!(
        matches!(result, Err((4, Failure::Mismatch { .. }))),
        "{result:?}"
    );
}

#[test]
fn an_empty_part_is_a_mistake_in_the_test() {
    let result = send_then(r#"contains_hex = [""]"#);
    assert!(
        matches!(result, Err((4, Failure::Invalid(_)))),
        "{result:?}"
    );
}
