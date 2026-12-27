//! The steps that create and inspect files.

use std::time::Duration;

use draugr_harness::{Failure, Runner, Test};

fn run(steps: &str) -> Result<(), (usize, Failure)> {
    let test: Test =
        toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test");
    Runner::new("/bin/cat", Duration::from_secs(2)).run(&test)
}

#[test]
fn writes_binary_files_in_new_folders_and_reads_them_back() {
    let result = run(
        r#"{ do = "write_file", path = "a/b/c.bin", hex = "00 ff", repeat = 3 },
           { do = "expect_file", path = "a/b/c.bin", hex = "00 ff 00 ff 00 ff" },
           { do = "make_dir", path = "a/empty" },
           { do = "expect_dir", path = "a", entries = ["empty", "b"] },
           { do = "expect_dir", path = "a/empty", entries = [] },
           { do = "expect_dir", path = ".", entries = ["a"] }"#,
    );
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn reports_wrong_contents_and_entries() {
    for check in [
        r#"{ do = "expect_file", path = "f", content = "b" }"#,
        r#"{ do = "expect_dir", path = ".", entries = [] }"#,
    ] {
        let result = run(&format!(
            r#"{{ do = "write_file", path = "f", content = "a" }}, {check}"#
        ));
        assert!(
            matches!(result, Err((2, Failure::Mismatch { .. }))),
            "{check}"
        );
    }
}

#[cfg(unix)]
#[test]
fn sets_the_modification_time_of_a_file() {
    // The shell compares the times of the two files.
    let test: Test = toml::from_str(
        r#"name = "t"
steps = [
  { do = "write_file", path = "old", content = "x" },
  { do = "write_file", path = "new", content = "x" },
  { do = "set_mtime", path = "old", unix = 1000 },
  { do = "set_mtime", path = "new", unix = 2000 },
  { do = "run", args = ["-c", "test old -ot new"] },
]"#,
    )
    .expect("valid test");
    let result = Runner::new("/bin/sh", Duration::from_secs(2)).run(&test);
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn set_mtime_needs_an_existing_file() {
    let result = run(r#"{ do = "set_mtime", path = "missing", unix = 0 }"#);
    assert!(matches!(result, Err((1, _))), "{result:?}");
}

#[cfg(unix)]
#[test]
fn creates_symbolic_links() {
    let result = run(r#"{ do = "write_file", path = "real", content = "x" },
           { do = "symlink", path = "d/link", target = "{dir}/real" },
           { do = "expect_file", path = "d/link", content = "x" }"#);
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn refuses_paths_outside_the_temp_dir() {
    for step in [
        r#"{ do = "write_file", path = "../x", content = "" }"#,
        r#"{ do = "make_dir", path = "/tmp/x" }"#,
    ] {
        assert!(matches!(run(step), Err((1, Failure::Invalid(_)))), "{step}");
    }
}
