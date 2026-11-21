// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! Move one file or directory (docs/kernel/userland.md §7).

extern crate alloc;

#[path = "common/destination.rs"]
mod destination;

use user_lib::console::{fprintf, path_error};
use user_lib::rename;

#[unsafe(no_mangle)]
pub fn main(argc: usize, argv: &[&str]) -> i32 {
    if argc != 3 {
        fprintf(2, format_args!("usage: mv <src> <dst>\n"));
        return 1;
    }
    let [src, dst] = [argv[1], argv[2]];
    let Ok(target) = destination::resolve(src, dst) else {
        return path_error("mv", dst);
    };
    if rename(src, &target) < 0 {
        return path_error(
            "mv",
            &alloc::format!("{} -> {}", src, target.trim_end_matches('\0')),
        );
    }
    0
}
