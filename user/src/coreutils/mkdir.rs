// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! `mkdir <path>` (docs/kernel/userland.md §7).

extern crate user_lib;

use user_lib::console::fprintf;
use user_lib::mkdir;

#[unsafe(no_mangle)]
pub fn main(argc: usize, argv: &[&str]) -> i32 {
    if argc != 2 {
        fprintf(2, format_args!("usage: mkdir <path>\n"));
        return 1;
    }
    if mkdir(argv[1], 0o755) < 0 {
        fprintf(2, format_args!("mkdir: {}: cannot create\n", argv[1]));
        return 1;
    }
    0
}
