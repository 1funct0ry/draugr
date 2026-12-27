//! The steps that send to and receive from a multicast group.

use std::time::Duration;

use draugr_harness::{Failure, Runner, Test};

fn run(steps: &str) -> Result<(), (usize, Failure)> {
    let test: Test =
        toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test");
    Runner::new("/bin/cat", Duration::from_secs(2)).run(&test)
}

#[test]
fn every_member_receives_and_can_answer() {
    let result = run(r#"{ do = "udp_join", sock = "a", group = "239.255.77.77" },
           { do = "udp_join", sock = "b", group = "239.255.77.77" },
           { do = "udp_open", sock = "c", to = "239.255.77.77" },
           { do = "udp_send", sock = "c", data = "who" },
           { do = "udp_expect", sock = "a", data = "who" },
           { do = "udp_expect", sock = "b", data = "who" },
           { do = "udp_send", sock = "a", data = "me" },
           { do = "udp_expect", sock = "c", data = "me" }"#);
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn a_bad_group_is_reported() {
    let result = run(r#"{ do = "udp_join", sock = "a", group = "nowhere" }"#);
    assert!(
        matches!(result, Err((1, Failure::Invalid(_)))),
        "{result:?}"
    );
}

#[test]
fn a_member_can_send_to_the_group_without_hearing_itself() {
    let result = run(r#"{ do = "udp_join", sock = "a", group = "239.255.77.78" },
           { do = "udp_join", sock = "b", group = "239.255.77.78" },
           { do = "udp_send", sock = "a", group = true, data = "here" },
           { do = "udp_expect", sock = "b", data = "here" },
           { do = "udp_expect_silence", sock = "a", ms = 100 }"#);
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn only_a_joined_socket_can_send_to_a_group() {
    let result = run(r#"{ do = "udp_open", sock = "a" },
           { do = "udp_send", sock = "a", group = true, data = "x" }"#);
    assert!(
        matches!(result, Err((2, Failure::Invalid(_)))),
        "{result:?}"
    );
}
