//! UsagePal Cloud — the app half of the link to the leaderboard backend.
//!
//! The division of labour here is deliberate and load-bearing: **Rust owns the
//! credential and the network, the webview owns none of it**. The device token
//! is read only by this module tree, never returned from a command, never
//! carried on an event, and never logged. The front end sees booleans, the
//! account metadata `/api/me` returns, and a status enum.
//!
//! That is the same discipline `openrouter_key.rs` already applies with its
//! `key_status` command, and it is easier to keep than to restore.

pub mod api;
pub mod auth;
pub mod commands;
pub mod state;
pub mod status;
pub mod sync;
pub mod token;
