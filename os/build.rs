// SPDX-License-Identifier: GPL-3.0-only
//! Compile the `linur-io/alloc` C heap for the kernel's target and link the
//! object (docs/kernel/alloc.md §5). The compiler logic is shared with `user/build.rs`.

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/cc.rs"));

static TARGET_PATH: &str = "../user/target/riscv64gc-unknown-none-elf/release/";

fn main() {
    println!("cargo:rerun-if-changed=../user/src/");
    println!("cargo:rerun-if-changed={}", TARGET_PATH);

    let object = compile_alloc();
    println!("cargo:rustc-link-arg={}", object.display());
}
