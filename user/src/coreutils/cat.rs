// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! `cat [file...]`: copy each file to fd 1, or fd 0 when there is no argument
//! (docs/kernel/userland.md §7).

extern crate user_lib;

use user_lib::console::path_error;
use user_lib::{OpenFlags, close, open, read, write};

/// Copy descriptor `fd` to fd 1; returns false on a read or write error.
fn copy(fd: usize) -> bool {
    let mut buffer = [0u8; 512];
    loop {
        let len = read(fd, &mut buffer);
        if len < 0 {
            return false;
        }
        if len == 0 {
            return true;
        }
        if write(1, &buffer[..len as usize]) < 0 {
            return false;
        }
    }
}

#[unsafe(no_mangle)]
pub fn main(argc: usize, argv: &[&str]) -> i32 {
    if argc == 1 {
        return if copy(0) {
            0
        } else {
            path_error("cat", "stdin")
        };
    }
    let mut status = 0;
    for path in &argv[1..] {
        let fd = open(path, OpenFlags::RDONLY, 0);
        if fd < 0 {
            status = path_error("cat", path);
            continue;
        }
        if !copy(fd as usize) {
            status = path_error("cat", path);
        }
        close(fd as usize);
    }
    status
}
