use std::path::Path;
use std::time::Duration;

use draugr_harness::{Failure, Runner, StageFile, Test};

fn test_from(steps: &str) -> Test {
    toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test")
}

fn runner() -> Runner {
    Runner::new("/bin/cat", Duration::from_secs(2))
}

#[test]
fn runs_a_program_and_checks_its_output() {
    let test =
        test_from(r#"{ do = "run", args = [], stdin = "hi\n", check = { stdout = "hi\n" } }"#);
    assert!(runner().run(&test).is_ok());
}

#[test]
fn reads_files_from_the_temp_dir() {
    let test = test_from(
        r#"{ do = "write_file", path = "a.txt", content = "port={port}" },
           { do = "run", args = ["a.txt"], check = { stdout_contains = ["port="] } }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[test]
fn scripts_both_ends_of_a_connection() {
    let test = test_from(
        r#"{ do = "listen", id = "l" },
           { do = "connect", conn = "c" },
           { do = "accept", conn = "s", on = "l" },
           { do = "send", conn = "c", data = "ping" },
           { do = "expect", conn = "s", data = "ping" },
           { do = "shutdown_write", conn = "c" },
           { do = "expect_eof", conn = "s" }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[test]
fn reports_the_failing_step() {
    let test = test_from(r#"{ do = "run", args = [], stdin = "a", check = { stdout = "b" } }"#);
    assert!(matches!(
        runner().run(&test),
        Err((1, Failure::Mismatch { .. }))
    ));
}

#[test]
fn sends_and_expects_hex_after_a_pause() {
    let test = test_from(
        r#"{ do = "listen", id = "l" },
           { do = "connect", conn = "c" },
           { do = "accept", conn = "s", on = "l" },
           { do = "send", conn = "c", hex = "00 ff" },
           { do = "pause", ms = 1 },
           { do = "send", conn = "c", hex = "80" },
           { do = "expect", conn = "s", hex = "00 ff 80" }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[test]
fn exchanges_data_in_both_directions() {
    // With no echoing peer, the harness reads its own transfer from the other end.
    let test = test_from(
        r#"{ do = "listen", id = "l" },
           { do = "connect", conn = "c" },
           { do = "accept", conn = "s", on = "l" },
           { do = "send", conn = "s", data = "abababab" },
           { do = "exchange", conn = "c", send = "xy", expect = "ab", repeat = 4 },
           { do = "expect", conn = "s", data = "xyxyxyxy" }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[test]
fn repeats_stdin_and_expected_stdout() {
    let test = test_from(
        r#"{ do = "run", args = [], stdin = "ab", stdin_repeat = 3, check = { stdout = "ab", stdout_repeat = 3 } }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[test]
fn scripts_both_ends_of_a_datagram_exchange() {
    let test = test_from(
        r#"{ do = "udp_bind", sock = "s", port = "{port2}" },
           { do = "udp_open", sock = "c", port = "{port2}" },
           { do = "udp_send", sock = "c", data = "" },
           { do = "udp_expect", sock = "s", data = "" },
           { do = "udp_send", sock = "s", hex = "00 ff" },
           { do = "udp_expect", sock = "c", hex = "00 ff" },
           { do = "udp_expect_silence", sock = "c", ms = 50 }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[test]
fn reports_an_unwanted_or_wrong_datagram() {
    for (last, step) in [
        (r#"{ do = "udp_expect_silence", sock = "s", ms = 500 }"#, 4),
        (r#"{ do = "udp_expect", sock = "s", data = "b" }"#, 4),
    ] {
        let test = test_from(&format!(
            r#"{{ do = "udp_bind", sock = "s" }},
               {{ do = "udp_open", sock = "c" }},
               {{ do = "udp_send", sock = "c", data = "a" }},
               {last}"#
        ));
        assert!(
            matches!(runner().run(&test), Err((n, Failure::Mismatch { .. })) if n == step),
            "{last}"
        );
    }
}

#[test]
fn connects_to_the_second_port() {
    let test = test_from(
        r#"{ do = "listen", id = "l", port = "{port2}" },
           { do = "connect", conn = "c", port = "{port2}" },
           { do = "accept", conn = "s", on = "l" },
           { do = "send", conn = "s", data = "hi" },
           { do = "expect", conn = "c", data = "hi" }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[test]
fn rejects_bad_payloads() {
    for payload in [r#"hex = "zz""#, r#"data = "a", hex = "61""#, ""] {
        let test = test_from(&format!(
            r#"{{ do = "listen", id = "l" }},
               {{ do = "connect", conn = "c" }},
               {{ do = "send", conn = "c", {payload} }}"#
        ));
        assert!(
            matches!(runner().run(&test), Err((3, Failure::Invalid(_)))),
            "{payload}"
        );
    }
}

#[test]
fn rejects_misspelled_keys() {
    for steps in [
        r#"{ do = "run", args = [], stdot = "b" }"#,
        r#"{ do = "run", args = [], check = { stdot = "b" } }"#,
    ] {
        let text = format!("name = \"t\"\nsteps = [{steps}]");
        assert!(toml::from_str::<Test>(&text).is_err(), "{steps}");
    }
}

#[test]
fn every_tutorial_stage_file_parses() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tutorials");
    for entry in std::fs::read_dir(root).expect("tutorials folder") {
        let path = entry.expect("entry").path();
        if !path.is_dir() {
            continue;
        }
        let file = path.join("stages.toml");
        let text = std::fs::read_to_string(&file).expect("stages.toml");
        toml::from_str::<StageFile>(&text).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    }
}

#[test]
fn interrupt_reaches_a_spawned_process() {
    let test = test_from(
        r#"{ do = "spawn", id = "p", args = ["30"] },
           { do = "interrupt", id = "p" },
           { do = "wait", id = "p" }"#,
    );
    let runner = Runner::new("/bin/sleep", Duration::from_secs(2));
    // sleep does not handle SIGINT, so it dies by signal instead of exiting 0.
    let Err((3, Failure::Mismatch { got, .. })) = runner.run(&test) else {
        panic!("expected a signal exit");
    };
    assert!(got.contains("signal: 2"), "{got}");
}

#[test]
fn captures_checks_and_replays_a_datagram() {
    let test = test_from(
        r#"{ do = "udp_bind", sock = "s" },
           { do = "udp_open", sock = "c" },
           { do = "udp_send", sock = "c", hex = "01 02 03", repeat = 2 },
           { do = "udp_recv", sock = "s", save = "a", len = 6, at = [ { offset = 3, hex = "01 02" } ] },
           { do = "udp_replay", sock = "s", saved = "a", patch = [ { offset = 0, hex = "ff" } ] },
           { do = "udp_recv", sock = "c", save = "b", same = { saved = "a", offset = 1, len = 5 }, within_ms = 1000 },
           { do = "udp_replay", sock = "s", saved = "a" },
           { do = "udp_expect", sock = "c", hex = "01 02 03", repeat = 2 }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[test]
fn builds_a_datagram_from_a_saved_one() {
    let test = test_from(
        r#"{ do = "udp_bind", sock = "s" },
           { do = "udp_open", sock = "c" },
           { do = "udp_send", sock = "c", hex = "0a 0b 0c 0d ff ff ff ff" },
           { do = "udp_recv", sock = "s", save = "q" },
           { do = "udp_send", sock = "s", hex = "00 00 00 00 00 00 00 00 00", copy = [ { saved = "q", from = 0, len = 4, to = 1 }, { saved = "q", from = 4, len = 4, to = 5 } ], add = [ { offset = 1, value = -1 }, { offset = 5, value = 3 } ] },
           { do = "udp_expect", sock = "c", hex = "00 0a 0b 0c 0c 00 00 00 02" }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[test]
fn rejects_a_copy_outside_either_datagram() {
    for part in [
        r#"copy = [ { saved = "q", from = 1, len = 2, to = 0 } ]"#,
        r#"copy = [ { saved = "q", from = 0, len = 2, to = 1 } ]"#,
        "add = [ { offset = 0, value = 1 } ]",
    ] {
        let test = test_from(&format!(
            r#"{{ do = "udp_bind", sock = "s" }},
               {{ do = "udp_open", sock = "c" }},
               {{ do = "udp_send", sock = "c", hex = "01 02" }},
               {{ do = "udp_recv", sock = "s", save = "q" }},
               {{ do = "udp_send", sock = "s", hex = "00 00", {part} }}"#
        ));
        assert!(
            matches!(runner().run(&test), Err((5, Failure::Invalid(_)))),
            "{part}"
        );
    }
}

#[test]
fn reports_a_datagram_that_differs() {
    for condition in [
        "len = 2",
        r#"at = [ { offset = 0, hex = "62" } ]"#,
        r#"at = [ { offset = 9, hex = "62" } ]"#,
    ] {
        let test = test_from(&format!(
            r#"{{ do = "udp_bind", sock = "s" }},
               {{ do = "udp_open", sock = "c" }},
               {{ do = "udp_send", sock = "c", data = "a" }},
               {{ do = "udp_recv", sock = "s", save = "x", {condition} }}"#
        ));
        assert!(
            matches!(runner().run(&test), Err((4, Failure::Mismatch { .. }))),
            "{condition}"
        );
    }
}

#[test]
fn waits_for_text_on_stderr() {
    let found = test_from(
        r#"{ do = "spawn", id = "p", args = ["-c", "echo ready >&2; sleep 1"] },
           { do = "await_stderr", id = "p", text = "ready" }"#,
    );
    let shell = Runner::new("/bin/sh", Duration::from_secs(5));
    assert!(shell.run(&found).is_ok());
    let missing = test_from(
        r#"{ do = "spawn", id = "p", args = ["-c", "exit 0"] },
           { do = "await_stderr", id = "p", text = "ready" }"#,
    );
    assert!(matches!(
        shell.run(&missing),
        Err((2, Failure::Mismatch { .. }))
    ));
}

#[test]
fn checks_numbers_and_absent_text() {
    for (check, passes) in [
        (
            r#"stdout_between = [ { prefix = "t=", min = 1.0, max = 2.0 } ]"#,
            true,
        ),
        (
            r#"stdout_between = [ { prefix = "t=", min = 2.0, max = 3.0 } ]"#,
            false,
        ),
        (
            r#"stdout_between = [ { prefix = "u=", min = 0.0, max = 9.0 } ]"#,
            false,
        ),
        (r#"stdout_lacks = ["lost"]"#, true),
        (r#"stdout_lacks = ["ms"]"#, false),
    ] {
        let test = test_from(&format!(
            r#"{{ do = "run", args = [], stdin = "t=1.5 ms", check = {{ {check} }} }}"#
        ));
        assert_eq!(runner().run(&test).is_ok(), passes, "{check}");
    }
}

#[test]
fn feeds_stdin_in_pieces_and_reads_stdout_while_running() {
    let test = test_from(
        r#"{ do = "spawn", id = "p", args = [], stdin = "a", stdin_repeat = 2, stdin_open = true },
           { do = "expect_stdout", id = "p", data = "aa" },
           { do = "stdin_send", id = "p", hex = "00 ff" },
           { do = "expect_stdout", id = "p", hex = "00 ff" },
           { do = "stdin_close", id = "p" },
           { do = "wait", id = "p" }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[test]
fn reports_wrong_output_from_a_running_program() {
    let test = test_from(
        r#"{ do = "spawn", id = "p", args = [], stdin = "a", stdin_open = true },
           { do = "expect_stdout", id = "p", data = "b" }"#,
    );
    assert!(matches!(
        runner().run(&test),
        Err((2, Failure::Mismatch { .. }))
    ));
}

#[test]
fn refuses_input_for_a_closed_stdin() {
    let test = test_from(
        r#"{ do = "spawn", id = "p", args = [] },
           { do = "stdin_send", id = "p", data = "a" }"#,
    );
    assert!(matches!(runner().run(&test), Err((2, Failure::Invalid(_)))));
}

#[test]
fn repeats_sent_and_expected_bytes() {
    let test = test_from(
        r#"{ do = "listen", id = "l" },
           { do = "connect", conn = "c" },
           { do = "accept", conn = "s", on = "l" },
           { do = "send", conn = "c", data = "ab", repeat = 3 },
           { do = "expect", conn = "s", data = "ab", repeat = 3 }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[test]
fn notices_data_or_eof_where_silence_was_expected() {
    for breaker in [
        r#"{ do = "send", conn = "c", data = "x" }"#,
        r#"{ do = "shutdown_write", conn = "c" }"#,
    ] {
        let test = test_from(&format!(
            r#"{{ do = "listen", id = "l" }},
               {{ do = "connect", conn = "c" }},
               {{ do = "accept", conn = "s", on = "l" }},
               {{ do = "expect_silence", conn = "s", ms = 50 }},
               {breaker},
               {{ do = "expect_silence", conn = "s", ms = 500 }}"#
        ));
        assert!(
            matches!(runner().run(&test), Err((6, Failure::Mismatch { .. }))),
            "{breaker}"
        );
    }
}

#[test]
fn checks_parts_of_a_line_and_leaves_the_rest() {
    let script = |check: &str| {
        test_from(&format!(
            r#"{{ do = "listen", id = "l" }},
               {{ do = "connect", conn = "c" }},
               {{ do = "accept", conn = "s", on = "l" }},
               {{ do = "send", conn = "c", data = "220 ready <7@x>\r\nnext" }},
               {check}"#
        ))
    };
    let good = script(
        r#"{ do = "expect_line", conn = "s", prefix = "220 ", contains = ["ready"], suffix = "@x>" },
           { do = "expect", conn = "s", data = "next" }"#,
    );
    assert!(runner().run(&good).is_ok());
    for bad in [
        r#"{ do = "expect_line", conn = "s", prefix = "530" }"#,
        r#"{ do = "expect_line", conn = "s", contains = ["busy"] }"#,
        r#"{ do = "expect_line", conn = "s", suffix = "\r" }"#,
    ] {
        assert!(
            matches!(
                runner().run(&script(bad)),
                Err((5, Failure::Mismatch { .. }))
            ),
            "{bad}"
        );
    }
}

#[test]
fn a_second_socket_can_aim_at_another_sockets_peer() {
    let test = test_from(
        r#"{ do = "udp_bind", sock = "s" },
           { do = "udp_open", sock = "c" },
           { do = "udp_send", sock = "c", data = "a" },
           { do = "udp_recv", sock = "s", save = "q", from_port_not = "{port}" },
           { do = "udp_open", sock = "other", peer_of = "s" },
           { do = "udp_send", sock = "other", head = "00 01", data = "ab", repeat = 2 },
           { do = "udp_expect", sock = "c", head = "00 01", data = "ab", repeat = 2 }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[test]
fn reports_a_datagram_from_the_wrong_sender() {
    for (sender, condition) in [
        ("s", r#"from_port_not = "{port}""#),
        ("other", "same_sender = true"),
    ] {
        let test = test_from(&format!(
            r#"{{ do = "udp_bind", sock = "s" }},
               {{ do = "udp_open", sock = "c" }},
               {{ do = "udp_send", sock = "c", data = "a" }},
               {{ do = "udp_recv", sock = "s", save = "q" }},
               {{ do = "udp_open", sock = "other", peer_of = "s" }},
               {{ do = "udp_send", sock = "{sender}", data = "b" }},
               {{ do = "udp_recv", sock = "c", save = "r", {condition} }}"#
        ));
        assert!(
            matches!(runner().run(&test), Err((7, Failure::Mismatch { .. }))),
            "{condition}"
        );
    }
}

#[test]
fn checks_absent_text_on_stderr() {
    let shell = Runner::new("/bin/sh", Duration::from_secs(5));
    for (needle, passes) in [("password", true), ("seen", false)] {
        let test = test_from(&format!(
            r#"{{ do = "run", args = ["-c", "echo seen >&2"], check = {{ stderr_lacks = ["{needle}"] }} }}"#
        ));
        assert_eq!(shell.run(&test).is_ok(), passes, "{needle}");
    }
}

#[test]
fn answers_a_challenge_and_tells_tokens_apart() {
    // RFC 1939 section 7 gives this timestamp, secret and digest.
    let test = test_from(
        r#"{ do = "listen", id = "l" },
           { do = "connect", conn = "c" },
           { do = "accept", conn = "s", on = "l" },
           { do = "send", conn = "s", data = "+OK <1896.697170952@dbc.mtview.ca.us>\r\n<2@h>\r\n" },
           { do = "expect_line", conn = "c", save = "first" },
           { do = "expect_line", conn = "c", differs_from = "first" },
           { do = "send_md5", conn = "c", saved = "first", append = "tanstaaf", before = "APOP mrose ", after = "\r\n" },
           { do = "expect", conn = "s", data = "APOP mrose c4c9334bac560ecc979e58001b3e22fb\r\n" }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[test]
fn rejects_a_repeated_token() {
    let test = test_from(
        r#"{ do = "listen", id = "l" },
           { do = "connect", conn = "c" },
           { do = "accept", conn = "s", on = "l" },
           { do = "send", conn = "s", data = "<a@h>\r\n<a@h>\r\n" },
           { do = "expect_line", conn = "c", save = "first" },
           { do = "expect_line", conn = "c", differs_from = "first" }"#,
    );
    assert!(matches!(
        runner().run(&test),
        Err((6, Failure::Mismatch { .. }))
    ));
}

#[cfg(unix)]
#[test]
fn changes_a_folder_mode() {
    let test = test_from(
        r#"{ do = "make_dir", path = "d" },
           { do = "set_mode", path = "d", mode = "500" },
           { do = "set_mode", path = "d", mode = "700" },
           { do = "write_file", path = "d/x", content = "" }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[test]
fn checks_order_ending_and_line_length_of_stdout() {
    for (check, passes) in [
        (r#"stdout_ordered = ["one", "two"]"#, true),
        (r#"stdout_ordered = ["two", "one"]"#, false),
        (r#"stdout_suffix = "two\r\n""#, true),
        (r#"stdout_suffix = "one\r\n""#, false),
        (r#"stdout_max_line = 3"#, true),
        (r#"stdout_max_line = 2"#, false),
    ] {
        let test = test_from(&format!(
            r#"{{ do = "run", args = [], stdin = "one\r\ntwo\r\n", check = {{ {check} }} }}"#
        ));
        assert_eq!(runner().run(&test).is_ok(), passes, "{check}");
    }
}

#[test]
fn sends_from_a_chosen_port_and_repeats_hex_bytes() {
    let test = test_from(
        r#"{ do = "udp_bind", sock = "s" },
           { do = "udp_open", sock = "c", from = "{port2}" },
           { do = "udp_send", sock = "c", hex = "01 00*3 ff*2" },
           { do = "udp_recv", sock = "s", save = "q", len = 6, at = [ { offset = 1, hex = "00*3 ff" } ] },
           { do = "udp_open", sock = "d" },
           { do = "udp_send", sock = "d", data = "x" },
           { do = "udp_recv", sock = "s", save = "r", from_port_not = "{port2}" },
           { do = "udp_send", sock = "c", data = "y" },
           { do = "udp_recv", sock = "s", save = "t", from_port_not = "{port2}" }"#,
    );
    // Only the last step fails, because `c` really does send from `{port2}`.
    assert!(matches!(
        runner().run(&test),
        Err((9, Failure::Mismatch { .. }))
    ));
}

#[test]
fn rejects_a_bad_hex_count() {
    let test = test_from(
        r#"{ do = "udp_open", sock = "c" },
           { do = "udp_send", sock = "c", hex = "00*x" }"#,
    );
    assert!(matches!(runner().run(&test), Err((2, Failure::Invalid(_)))));
}

#[test]
fn keeps_received_bytes_and_copies_them_into_a_reply() {
    let test = test_from(
        r#"{ do = "listen", id = "l" },
           { do = "connect", conn = "c" },
           { do = "accept", conn = "s", on = "l" },
           { do = "send", conn = "c", hex = "12 34 ff" },
           { do = "recv", conn = "s", save = "q", len = 3, at = [{ offset = 2, hex = "ff" }] },
           { do = "send", conn = "s", hex = "00 00 aa", copy = [{ saved = "q", from = 0, len = 2, to = 0 }] },
           { do = "expect", conn = "c", hex = "12 34 aa" }"#,
    );
    assert!(runner().run(&test).is_ok());
}

#[cfg(unix)]
#[test]
fn splits_a_port_into_its_two_bytes() {
    let test = test_from(
        r#"{ do = "run", args = ["-c", "test $(({port2_hi} * 256 + {port2_lo})) -eq {port2}"] }"#,
    );
    let sh = Runner::new("/bin/sh", Duration::from_secs(2));
    assert!(sh.run(&test).is_ok());
}

#[cfg(unix)]
#[test]
fn puts_a_port_into_a_hex_payload() {
    // The harness reads back the two bytes as numbers and compares them.
    let test = test_from(
        r#"{ do = "spawn", id = "p", args = ["-c", "printf '\\%o\\%o' {port2_hi} {port2_lo} > fmt; printf \"$(cat fmt)\""] },
           { do = "expect_stdout", id = "p", hex = "{port2_hex}" }"#,
    );
    let sh = Runner::new("/bin/sh", Duration::from_secs(2));
    let result = sh.run(&test);
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn an_eof_that_comes_too_late_fails() {
    let steps = |wait: &str| {
        test_from(&format!(
            r#"{{ do = "listen", id = "l", port = "{{port4}}" }},
               {{ do = "connect", conn = "c", port = "{{port4}}" }},
               {{ do = "accept", conn = "s", on = "l" }},
               {wait}"#
        ))
    };
    let open = steps(r#"{ do = "expect_eof", conn = "c", within_ms = 100 }"#);
    assert!(runner().run(&open).is_err());
    let closed = steps(
        r#"{ do = "close", conn = "s" }, { do = "expect_eof", conn = "c", within_ms = 1000 }"#,
    );
    assert!(runner().run(&closed).is_ok());
}
