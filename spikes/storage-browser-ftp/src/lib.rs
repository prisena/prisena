//! WP11a-0 FTP/FTPS read-only browsing library-selection prototype.
//!
//! Two routes are compared with one TLS configuration and one bounded MLSD
//! parser:
//!
//! - `client`: a hand-written minimal read-only FTPS client on the tokio,
//!   tokio-rustls and rustls (ring) identities the Host graph already has;
//! - `supp` (feature `suppaftp-route`): suppaftp 12.2.1 with its
//!   `tokio-rustls-ring` feature.
//!
//! This is excluded spike code. It is not adopted, and it grants no
//! application network, credential or browsing authority.

pub mod client;
pub mod evidence;
pub mod limits;
pub mod meter;
pub mod mlsd;
pub mod relay;
pub mod reply;
#[cfg(feature = "suppaftp-route")]
pub mod supp;
pub mod tls;

#[cfg(test)]
mod fake_server;
#[cfg(test)]
mod tests;
