// SPDX-License-Identifier: GPL-3.0-only
//! Compile the `linur-io/alloc` C heap for the user programs and link the
//! object into every binary (docs/kernel/alloc.md §5); `cargo:rustc-link-arg` applies
//! to all binaries of this package.

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/cc.rs"));

fn main() {
    let object = compile_alloc();
    println!("cargo:rustc-link-arg={}", object.display());
}
