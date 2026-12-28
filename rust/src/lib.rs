//! ECHO backend: stores end-to-end encrypted messages and serves the web client.
//!
//! The server handles ciphertext and a hash of an access proof. Message plaintext and
//! the master secret stay in the browser and are never part of a request.
#![forbid(unsafe_code)]

pub mod app;
pub mod config;
pub mod error;
pub mod models;
pub mod origin;
pub mod proxy;
pub mod server;
pub mod store;
