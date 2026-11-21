// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! `rm <path>`: unlink one file; a directory is an error (docs/kernel/userland.md §7).

extern crate user_lib;

use user_lib::console::fprintf;
use user_lib::unlink;

#[unsafe(no_mangle)]
pub fn main(argc: usize, argv: &[&str]) -> i32 {
    if argc != 2 {
        fprintf(2, format_args!("usage: rm <path>\n"));
        return 1;
    }
    if unlink(argv[1]) < 0 {
        fprintf(2, format_args!("rm: {}: cannot remove\n", argv[1]));
        return 1;
    }
    0
}
