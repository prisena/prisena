//! Server-side observations through `docker exec` into the disposable fixture.
//!
//! These read the OpenSSH container's own process table, so handle and
//! channel counts come from the server rather than from client bookkeeping.

use std::process::Command;

use crate::env::Harness;

/// Runs as container root. run.sh adds CAP_SYS_PTRACE to the fixture so
/// root may readlink other users' /proc/<pid>/fd entries (sshd marks the
/// session processes non-dumpable, so even their own uid cannot).
fn exec(h: &Harness, args: &[&str]) -> std::process::Output {
    let mut cmd = Command::new(&h.docker);
    cmd.arg("exec").arg(&h.container).args(args);
    cmd.output().expect("docker exec")
}

/// sftp-server processes, their open directory/file descriptors under /data,
/// and evil fixture processes. One JSON object from `probe.py`.
pub fn probe(h: &Harness) -> serde_json::Value {
    let out = exec(h, &["python3", "/opt/harness/probe.py"]);
    serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
        serde_json::json!({
            "error": String::from_utf8_lossy(&out.stderr).to_string(),
        })
    })
}

pub fn sftp_server_pids(h: &Harness) -> Vec<u64> {
    let v = probe(h);
    v["sftpServers"]
        .as_array()
        .map(|a| a.iter().filter_map(|p| p["pid"].as_u64()).collect())
        .unwrap_or_default()
}

/// Total `/data` descriptors held by all sftp-server processes.
pub fn data_fds(v: &serde_json::Value) -> u64 {
    v["sftpServers"]
        .as_array()
        .map(|a| a.iter().filter_map(|p| p["dataFds"].as_u64()).sum())
        .unwrap_or(0)
}

pub fn sftp_server_count(v: &serde_json::Value) -> u64 {
    v["sftpServers"]
        .as_array()
        .map(|a| a.len() as u64)
        .unwrap_or(0)
}

pub fn signal(h: &Harness, pid: u64, sig: &str) {
    let pid = pid.to_string();
    let out = exec(h, &["kill", &format!("-{sig}"), &pid]);
    assert!(out.status.success(), "kill -{sig} {pid} failed: {:?}", out);
}

/// Replace the main server's ed25519/ecdsa/rsa host keys inside the container
/// and reload sshd. Returns the new fingerprints reported by ssh-keygen.
pub fn rotate_host_keys(h: &Harness) -> Vec<String> {
    let out = exec(h, &["/bin/sh", "/opt/harness/rotate_host_keys.sh"]);
    assert!(out.status.success(), "rotate failed: {:?}", out);
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.starts_with("SHA256:"))
        .map(|l| l.to_owned())
        .collect()
}

/// Count /data entries with readdir(3) only (no lstat), as the ground truth
/// for comparing what the SFTP server reported.
pub fn readdir_count(h: &Harness, dir: &str) -> serde_json::Value {
    let out = exec(h, &["python3", "/opt/harness/probe.py", "--readdir", dir]);
    serde_json::from_slice(&out.stdout).unwrap_or(serde_json::Value::Null)
}
