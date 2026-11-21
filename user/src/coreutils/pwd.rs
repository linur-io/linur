// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! Print the current working directory (docs/kernel/userland.md §7).

extern crate alloc;

use user_lib::console::fprintf;
use user_lib::getcwd;

#[unsafe(no_mangle)]
pub fn main(argc: usize, _argv: &[&str]) -> i32 {
    if argc != 1 {
        fprintf(2, format_args!("usage: pwd\n"));
        return 1;
    }
    let mut buffer = alloc::vec![0u8; 4096];
    let len = getcwd(&mut buffer);
    if len <= 0 {
        fprintf(2, format_args!("pwd: cannot read current directory\n"));
        return 1;
    }
    let path = core::str::from_utf8(&buffer[..len as usize - 1]).unwrap();
    fprintf(1, format_args!("{path}\n"));
    0
}
