//! Media Inventory core: the data model, validation, search and storage
//! shared by the server, the CLI, the MCP server and the desktop app.

pub mod archive;
#[cfg(feature = "net")]
pub mod client;
pub mod model;
pub mod photos;
pub mod query;
pub mod search;
pub mod store;
pub mod token;

/// Version of this library (and the apps built from it).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
