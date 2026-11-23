//! Harness configuration supplied by `run.sh` through environment variables.
//!
//! Secrets are read from the run's temporary directory into zeroizing owners
//! here, standing in for vault-supplied bytes. Libraries under evaluation only
//! ever see in-memory values; none of them is given a path.

use std::path::PathBuf;

use zeroize::Zeroizing;

#[derive(Clone)]
pub struct Harness {
    pub addr: String,
    pub weak_addr: String,
    pub user: String,
    pub secrets: PathBuf,
    pub container: String,
    pub docker: String,
}

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} must be set by run.sh"))
}

impl Harness {
    pub fn from_env() -> Self {
        Self {
            addr: var("SB_ADDR"),
            weak_addr: var("SB_WEAK_ADDR"),
            user: var("SB_USER"),
            secrets: PathBuf::from(var("SB_SECRETS")),
            container: var("SB_CONTAINER"),
            docker: var("SB_DOCKER"),
        }
    }

    fn read_secret(&self, file: &str) -> Zeroizing<String> {
        let bytes = std::fs::read(self.secrets.join(file))
            .unwrap_or_else(|e| panic!("cannot read harness secret {file}: {e}"));
        let text = String::from_utf8(bytes).expect("harness secrets are UTF-8");
        Zeroizing::new(text.trim_end_matches('\n').to_owned())
    }

    pub fn password(&self) -> Zeroizing<String> {
        self.read_secret("password")
    }

    pub fn passphrase(&self) -> Zeroizing<String> {
        self.read_secret("passphrase")
    }

    /// OpenSSH-format private key text (`id_ed25519`, `id_ecdsa`, `id_rsa`).
    pub fn private_key(&self, name: &str) -> Zeroizing<String> {
        let mut text = self.read_secret(name);
        text.push('\n');
        text
    }

    /// The main server's host-key fingerprints as computed by `ssh-keygen -lf`
    /// on the generated keys before the container started (out-of-band truth).
    pub fn expected_host_fingerprints(&self) -> Vec<String> {
        let text = std::fs::read_to_string(self.secrets.join("host_fingerprints"))
            .expect("host_fingerprints written by run.sh");
        text.lines()
            .map(|l| l.trim().to_owned())
            .filter(|l| !l.is_empty())
            .collect()
    }

    pub fn weak_host_fingerprint(&self) -> String {
        std::fs::read_to_string(self.secrets.join("weak_host_fingerprint"))
            .expect("weak_host_fingerprint written by run.sh")
            .trim()
            .to_owned()
    }
}
