// SPDX-License-Identifier: GPL-3.0-only
// Shared by `os/build.rs` and `user/build.rs`: compile the `linur-io/alloc` C
// heap for cargo's target and return the object path (docs/kernel/alloc.md §5).
//
// Included rather than imported: `include!` keeps the kernel free of a helper
// crate whose only job would be these sixty lines.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Compilers to try in order: `clang` is not always installed unversioned.
const CLANG: [&str; 6] = [
    "clang",
    "clang-19",
    "clang-20",
    "clang-21",
    "clang-22",
    "clang-18",
];

/// Compile `../alloc/src/lr_alloc.c` for `$TARGET`; return `$OUT_DIR/alloc.o`.
fn compile_alloc() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let submodule = manifest.join("../alloc");
    let source = submodule.join("src/lr_alloc.c");
    if !source.exists() {
        panic!(
            "{} is missing: run `git submodule update --init` (docs/kernel/alloc.md §6)",
            source.display()
        );
    }
    println!("cargo:rerun-if-changed={}", submodule.display());
    println!("cargo:rerun-if-env-changed=CLANG");

    let object = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("alloc.o");
    let clang = compiler();
    let mut cc = Command::new(&clang);
    cc.args([
        "-std=c17",
        "-O2",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-ffreestanding",
        "-fno-stack-protector",
        "-fno-pic",
    ])
    .arg("-I")
    .arg(submodule.join("include"))
    .arg("-c")
    .arg(&source)
    .arg("-o")
    .arg(&object);
    match std::env::var("TARGET").unwrap().as_str() {
        "riscv64gc-unknown-none-elf" => {
            cc.args([
                "--target=riscv64-unknown-elf",
                "-march=rv64gc",
                "-mabi=lp64d",
                "-mcmodel=medany",
            ]);
        }
        "x86_64-unknown-none" => {
            cc.args(["--target=x86_64-unknown-none", "-mno-red-zone"]);
        }
        target => panic!("no clang flags for target {target} (docs/kernel/alloc.md §5)"),
    }
    let status = cc
        .status()
        .unwrap_or_else(|e| panic!("cannot run {}: {e}", clang.display()));
    assert!(
        status.success(),
        "clang failed to compile {}",
        source.display()
    );
    object
}

/// The first compiler that answers `--version`, honouring `$CLANG`.
fn compiler() -> PathBuf {
    if let Ok(clang) = std::env::var("CLANG") {
        return PathBuf::from(clang);
    }
    CLANG
        .iter()
        .map(PathBuf::from)
        .find(|candidate| {
            Command::new(candidate)
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        })
        .unwrap_or_else(|| panic!("no clang found: install one or set CLANG (docs/kernel/alloc.md §5)"))
}
