//! The step that drives several connections at once.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use draugr_harness::{Failure, Runner, Test};

/// Echoes lines on the two connections it accepts, then runs the steps.
fn run(part: &str) -> Result<(), (usize, Failure)> {
    let server = TcpListener::bind("127.0.0.1:0").expect("listener");
    let port = server.local_addr().expect("address").port();
    thread::spawn(move || {
        for stream in server.incoming().take(2).flatten() {
            thread::spawn(move || {
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
                    if (&stream).write_all(line.as_bytes()).is_err() {
                        break;
                    }
                    line.clear();
                }
            });
        }
    });
    let steps = format!(
        r#"{{ do = "connect", conn = "a", port = "{port}" }},
           {{ do = "connect", conn = "b", port = "{port}" }},
           {{ do = "race", parts = [
               {{ conn = "a", send = "x\r\n", expect = "x\r\n", repeat = 100 }},
               {part},
           ] }}"#
    );
    let test: Test =
        toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test");
    Runner::new("/bin/cat", Duration::from_secs(2)).run(&test)
}

#[test]
fn runs_every_part() {
    let result =
        run(r#"{ conn = "b", send = "v 1\r\n", lines = 100, prefix = "v ", repeat = 100 }"#);
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn reports_a_wrong_line() {
    let result = run(r#"{ conn = "b", send = "w\r\n", lines = 1, prefix = "v" }"#);
    assert!(
        matches!(result, Err((3, Failure::Mismatch { .. }))),
        "{result:?}"
    );
}

#[test]
fn a_part_needs_one_kind_of_answer() {
    let result = run(r#"{ conn = "b", send = "w\r\n" }"#);
    assert!(
        matches!(result, Err((3, Failure::Invalid(_)))),
        "{result:?}"
    );
}
