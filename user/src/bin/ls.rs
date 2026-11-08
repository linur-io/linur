// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! `ls [path]`: one entry per line, directory order (docs/kernel/userland.md §7).

extern crate alloc;

extern crate user_lib;

use user_lib::console::fprintf;
use user_lib::{DT_DIR, OpenFlags, Stat, close, dirents, getcwd, getdents, open, stat};

/// Print every entry of the directory open on `fd`, skipping `.` and `..`.
fn list(fd: usize) -> i32 {
    let mut buffer = [0u8; 512];
    loop {
        let len = getdents(fd, &mut buffer);
        if len <= 0 {
            return if len < 0 { 1 } else { 0 };
        }
        for entry in dirents(&buffer, len as usize) {
            if entry.name == "." || entry.name == ".." {
                continue;
            }
            fprintf(1, format_args!("{}\n", entry.name));
        }
    }
}

#[unsafe(no_mangle)]
pub fn main(argc: usize, argv: &[&str]) -> i32 {
    let mut path_buffer = [0u8; 256];
    let path = if argc > 1 {
        argv[1]
    } else if getcwd(&mut path_buffer) > 0 {
        core::str::from_utf8(&path_buffer)
            .unwrap()
            .trim_end_matches('\0')
    } else {
        "/"
    };
    let mut info = Stat::default();
    if stat(path, &mut info) < 0 {
        fprintf(2, format_args!("ls: {}: no such file\n", path));
        return 1;
    }
    if info.mode & user_lib::S_IFMT != user_lib::S_IFDIR {
        fprintf(1, format_args!("{}\n", path));
        return 0;
    }
    let fd = open(path, OpenFlags::RDONLY | OpenFlags::DIRECTORY, 0);
    if fd < 0 {
        fprintf(2, format_args!("ls: {}: cannot open\n", path));
        return 1;
    }
    let status = list(fd as usize);
    close(fd as usize);
    let _ = DT_DIR;
    status
}
