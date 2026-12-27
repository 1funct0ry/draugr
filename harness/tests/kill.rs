//! The `kill` step, which tests crash recovery.
#![cfg(unix)]

use std::time::Duration;

use draugr_harness::{Runner, Test};

fn run(steps: &str) -> Result<(), String> {
    let test: Test =
        toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test");
    Runner::new("/bin/cat", Duration::from_secs(2))
        .run(&test)
        .map_err(|(step, failure)| format!("step {step}: {failure}"))
}

#[test]
fn a_killed_process_is_gone_and_its_id_is_free() {
    let spawn = r#"{ do = "spawn", id = "p", args = [], stdin_open = true }"#;
    let kill = r#"{ do = "kill", id = "p" }"#;
    assert_eq!(run(&format!("{spawn}, {kill}, {spawn}, {kill}")), Ok(()));
    let gone = run(&format!("{spawn}, {kill}, {{ do = \"wait\", id = \"p\" }}"));
    assert!(gone.is_err(), "a killed process could still be waited for");
}
