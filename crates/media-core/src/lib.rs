//! Media Inventory core: the data model, validation, search and storage
//! shared by the server, the CLI, the MCP server and the desktop app.

pub mod archive;
pub mod autofill;
#[cfg(feature = "net")]
pub mod client;
pub mod cover_lookup;
pub mod covers;
pub mod integrations;
pub mod isbn;
pub mod model;
pub mod photos;
pub mod query;
pub mod search;
pub mod store;
pub mod token;

/// Version of this library (and the apps built from it).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Percent-encodes a URL query or path value.
pub fn encode(value: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}
