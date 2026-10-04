//! A remote-reading Worker's confinement keeps the network and nothing more
//! (ADR-0167). Its own test binary: confinement is process-wide.

use std::io::{Read, Write};
use std::net::ToSocketAddrs;

use prisena_format_worker_runtime::{Confinement, confine_process};

#[test]
fn a_remote_reading_process_connects_and_resolves_but_opens_no_path() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().canonicalize().unwrap();
    std::fs::write(root.join("secret"), b"secret").unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.write_all(b"reached").unwrap();
    });

    confine_process(Confinement {
        network: true,
        scratch: None,
    })
    .unwrap();

    let mut reply = String::new();
    std::net::TcpStream::connect(address)
        .unwrap()
        .read_to_string(&mut reply)
        .unwrap();
    server.join().unwrap();
    assert_eq!(reply, "reached");
    assert!(("localhost", 80).to_socket_addrs().is_ok());
    // A public name resolves and connects too, given one this machine can
    // reach in `PRISENA_CONFINEMENT_DNS_NAME`.
    if let Ok(name) = std::env::var("PRISENA_CONFINEMENT_DNS_NAME") {
        let reached = (name.as_str(), 443)
            .to_socket_addrs()
            .unwrap()
            .any(|address| {
                std::net::TcpStream::connect_timeout(&address, std::time::Duration::from_secs(3))
                    .is_ok()
            });
        assert!(reached, "{name}");
    }
    assert!(std::fs::File::open(root.join("secret")).is_err());
    assert!(std::fs::File::create(root.join("planted")).is_err());
}
