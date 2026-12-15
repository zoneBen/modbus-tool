//! Embedded automation task system (assistant features + Rust sshtool engine).

pub mod audit;
pub mod commands;
pub mod history;
pub mod manager;
pub mod model;
pub mod package;
pub mod projects;
pub mod remote;
pub mod storage;

pub use manager::AutomationManager;
