// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! Remove one empty directory (docs/kernel/userland.md §7).

use user_lib::console::{fprintf, path_error};
use user_lib::rmdir;

#[unsafe(no_mangle)]
pub fn main(argc: usize, argv: &[&str]) -> i32 {
    if argc != 2 {
        fprintf(2, format_args!("usage: rmdir <path>\n"));
        return 1;
    }
    if rmdir(argv[1]) < 0 {
        return path_error("rmdir", argv[1]);
    }
    0
}
