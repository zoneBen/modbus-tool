//! Rust port of the sshtool automation engine.
//!
//! The crate is independent of Tauri and is used by `src-tauri` for task
//! automation (YAML task scripts, templates, expressions, SSH/SFTP execution
//! and structured reports).

pub mod error;
pub mod executor;
pub mod expr;
pub mod model;
pub mod report;
pub mod template;
pub mod transport;
pub mod util;
pub mod validate;
pub mod value;

pub use error::{EngineError, Result};
pub use model::{Handler, Step, Task, TaskFile};
pub use value::Value;
