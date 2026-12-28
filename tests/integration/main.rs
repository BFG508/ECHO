//! Tests against real SQLite files, the real router and the real executable.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod api;
mod contract;
#[path = "../red_team/corpus.rs"]
mod corpus;
mod process;
mod store;
mod support;
