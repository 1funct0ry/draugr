//! TLS on the harness's connections, with `openssl` as the other end.

use std::time::Duration;

use draugr_harness::{Failure, Runner, Test};

fn run(steps: &str) -> Result<(), (usize, Failure)> {
    let test: Test =
        toml::from_str(&format!("name = \"t\"\nsteps = [{steps}]")).expect("valid test");
    Runner::new("openssl", Duration::from_secs(10)).run(&test)
}

const CERTS: &str = r#"{ do = "make_ca", id = "ca", path = "ca.pem" },
   { do = "make_cert", ca = "ca", names = ["dns.test", "127.0.0.1"], cert = "srv.pem", key = "srv.key" }"#;

const CLIENT: &str = r#"{ do = "listen", id = "l" },
   { do = "spawn", id = "c", stdin_open = true, args = ["s_client", "-connect", "127.0.0.1:{port}", "-CAfile", "{dir}/ca.pem", "-verify_return_error", "-servername", "dns.test", "-quiet"] }"#;

#[test]
fn serves_tls_and_ends_with_close_notify() {
    let result = run(&format!(
        r#"{CERTS}, {CLIENT},
           {{ do = "accept", conn = "s", on = "l", tls = {{ cert = "srv.pem", key = "srv.key" }} }},
           {{ do = "stdin_send", id = "c", data = "ping\n" }},
           {{ do = "expect", conn = "s", data = "ping\n" }},
           {{ do = "send", conn = "s", data = "pong\n" }},
           {{ do = "expect_stdout", id = "c", data = "pong\n" }},
           {{ do = "shutdown_write", conn = "s" }}"#
    ));
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn reports_a_handshake_the_peer_refuses() {
    // The certificate is from an authority the client was not given.
    let steps = format!(
        r#"{CERTS},
           {{ do = "make_ca", id = "other", path = "other.pem" }},
           {{ do = "make_cert", ca = "other", names = ["dns.test"], cert = "bad.pem", key = "bad.key" }},
           {CLIENT}"#
    );
    let accept =
        r#"{ do = "accept", conn = "s", on = "l", tls = { cert = "bad.pem", key = "bad.key""#;
    let expected = run(&format!(r#"{steps}, {accept}, fails = "" }} }}"#));
    assert!(expected.is_ok(), "{expected:?}");
    let unexpected = run(&format!("{steps}, {accept} }} }}"));
    assert!(
        matches!(unexpected, Err((7, Failure::Io { .. }))),
        "{unexpected:?}"
    );
}

#[test]
fn connects_with_tls_and_checks_the_certificate() {
    let server = r#"{ do = "spawn", id = "s", stdin_open = true, args = ["s_server", "-accept", "{port}", "-cert", "{dir}/srv.pem", "-key", "{dir}/srv.key", "-quiet"] }"#;
    let tls =
        r#"tls = { ca = "ca.pem", name = "dns.test", peer_cert = "srv.pem", expect_alpn = "" }"#;
    let result = run(&format!(
        r#"{CERTS}, {server},
           {{ do = "connect", conn = "c", {tls} }},
           {{ do = "send", conn = "c", data = "ping\n" }},
           {{ do = "expect_stdout", id = "s", data = "ping\n" }},
           {{ do = "stdin_send", id = "s", data = "pong\n" }},
           {{ do = "expect", conn = "c", data = "pong\n" }}"#
    ));
    assert!(result.is_ok(), "{result:?}");
    let wrong = run(&format!(
        r#"{CERTS}, {server},
           {{ do = "connect", conn = "c", tls = {{ ca = "ca.pem", name = "other.test", fails = "NotValidForName" }} }}"#
    ));
    assert!(wrong.is_ok(), "{wrong:?}");
}

#[test]
fn upgrades_a_plain_connection() {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    // A relay that greets in plain text, then passes every byte to `s_server`.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let front = listener.local_addr().expect("address").port();
    std::thread::spawn(move || {
        let (mut client, _) = listener.accept().expect("accept");
        let mut request = [0; 6];
        client.read_exact(&mut request).expect("request");
        let mut back = [0; 2];
        client.read_exact(&mut back).expect("port");
        let back = u16::from_be_bytes(back);
        client.write_all(b"go\n").expect("reply");
        let server = loop {
            match TcpStream::connect(("127.0.0.1", back)) {
                Ok(server) => break server,
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        let (mut up, mut down) = (
            server.try_clone().expect("clone"),
            client.try_clone().expect("clone"),
        );
        std::thread::spawn(move || std::io::copy(&mut client, &mut up));
        let mut server = server;
        let _ = std::io::copy(&mut server, &mut down);
    });
    let result = run(&format!(
        r#"{CERTS},
           {{ do = "spawn", id = "s", stdin_open = true, args = ["s_server", "-accept", "{{port}}", "-cert", "{{dir}}/srv.pem", "-key", "{{dir}}/srv.key", "-quiet"] }},
           {{ do = "connect", conn = "c", port = "{front}" }},
           {{ do = "send", conn = "c", data = "hello\n" }},
           {{ do = "send", conn = "c", hex = "{{port_hex}}" }},
           {{ do = "expect", conn = "c", data = "go\n" }},
           {{ do = "start_tls", conn = "c", tls = {{ ca = "ca.pem", name = "dns.test" }} }},
           {{ do = "send", conn = "c", data = "ping\n" }},
           {{ do = "expect_stdout", id = "s", data = "ping\n" }},
           {{ do = "stdin_send", id = "s", data = "pong\n" }},
           {{ do = "expect", conn = "c", data = "pong\n" }}"#
    ));
    assert!(result.is_ok(), "{result:?}");
}
