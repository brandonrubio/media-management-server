//! Shared by the `media` command line tool and the `media-mcp` server:
//! choosing a data source, the operations both offer, and plain-text output.

pub mod ops;
pub mod source;
pub mod text;

pub use source::{Source, SourceOptions};

/// Process exit codes, documented in docs/cli.md.
pub mod exit {
    pub const OK: u8 = 0;
    pub const ERROR: u8 = 1;
    pub const USAGE: u8 = 2;
    pub const NOT_FOUND: u8 = 3;
    pub const INVALID: u8 = 4;
}
