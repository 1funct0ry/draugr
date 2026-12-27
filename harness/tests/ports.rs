//! Alone in this file, so that the many ports it takes cannot collide with
//! those of other tests: each file is a process of its own.
#![cfg(unix)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use draugr_harness::{Runner, Test};

#[test]
fn reserved_ports_stay_free_while_processes_start() {
    let test = |steps: &str| -> Test {
        toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test")
    };
    let spawns = test(r#"{ do = "run", args = [] }"#);
    let listens = test(r#"{ do = "listen", id = "l" }"#);
    let runner = Runner::new("/bin/cat", Duration::from_secs(2));
    let done = AtomicBool::new(false);
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    // Its own reservation can clash with a listener below;
                    // only the listeners are under test.
                    let _ = runner.run(&spawns);
                }
            });
        }
        let failed = (0..2000).filter(|_| runner.run(&listens).is_err()).count();
        done.store(true, Ordering::Relaxed);
        assert_eq!(failed, 0, "reserved ports were still held");
    });
}
