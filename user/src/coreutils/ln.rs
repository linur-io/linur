// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! `ln <old> <new>`: a hard link; the filesystem has no symbolic links
//! (docs/kernel/userland.md §7).

extern crate user_lib;

use user_lib::console::fprintf;
use user_lib::link;

#[unsafe(no_mangle)]
pub fn main(argc: usize, argv: &[&str]) -> i32 {
    if argc != 3 {
        fprintf(2, format_args!("usage: ln <old> <new>\n"));
        return 1;
    }
    if link(argv[1], argv[2]) < 0 {
        fprintf(2, format_args!("ln: {}: cannot link\n", argv[2]));
        return 1;
    }
    0
}
