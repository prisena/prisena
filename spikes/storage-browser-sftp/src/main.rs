//! Storage-browser SFTP library selection spike (WP10a-0).
//!
//! Each subcommand runs one scenario in its own process and prints one JSON
//! object. `run.sh` starts the disposable OpenSSH container, supplies the
//! generated test secrets through a temporary directory and collects output.

mod alloc_track;
mod env;
mod measure;
mod mini;
mod scenarios;
mod server;
mod tally;
mod transport;
mod trust;

#[cfg(feature = "openssh-sftp-candidate")]
mod cand_openssh_sftp;
#[cfg(feature = "russh-sftp-candidate")]
mod cand_russh_sftp;
#[cfg(feature = "ssh2-candidate")]
mod cand_ssh2;

#[global_allocator]
static ALLOC: alloc_track::Tracking = alloc_track::Tracking;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(scenario) = args.first().cloned() else {
        eprintln!("usage: prisena-storage-browser-sftp-spike <scenario> [args]");
        eprintln!("scenarios: {}", scenarios::NAMES.join(", "));
        std::process::exit(2);
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("tokio runtime");
    let value = rt.block_on(scenarios::run(&scenario, &args[1..]));
    println!("{}", serde_json::to_string_pretty(&value).expect("json"));
}
