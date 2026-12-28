//! Rebuilds the crate when an embedded SQL migration changes.
#![forbid(unsafe_code)]

fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
