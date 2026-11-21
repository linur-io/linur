// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! `ls [path]`: one entry per line, sorted by name (docs/kernel/userland.md §7).

extern crate alloc;

extern crate user_lib;

use alloc::vec::Vec;
use user_lib::console::fprintf;
use user_lib::{DT_DIR, OpenFlags, Stat, close, dirents, getdents, open, stat};

/// Print every entry of the directory open on `fd`, skipping `.` and `..`.
fn list(fd: usize) -> i32 {
    let mut buffer = [0u8; 512];
    let mut entries = Vec::new();
    loop {
        let len = getdents(fd, &mut buffer);
        if len < 0 {
            return 1;
        }
        if len == 0 {
            break;
        }
        entries.extend(
            dirents(&buffer, len as usize)
                .into_iter()
                .filter(|entry| entry.name != "." && entry.name != ".."),
        );
    }
    entries.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    for entry in entries {
        let suffix = if entry.dtype == DT_DIR { "/" } else { "" };
        fprintf(1, format_args!("{}{suffix}\n", entry.name));
    }
    0
}

#[unsafe(no_mangle)]
pub fn main(argc: usize, argv: &[&str]) -> i32 {
    if argc > 2 {
        fprintf(2, format_args!("usage: ls [path]\n"));
        return 1;
    }
    let path = argv.get(1).copied().unwrap_or(".\0");
    let display = path.trim_end_matches('\0');
    let mut info = Stat::default();
    if stat(path, &mut info) < 0 {
        fprintf(2, format_args!("ls: {display}: no such file\n"));
        return 1;
    }
    if info.mode & user_lib::S_IFMT != user_lib::S_IFDIR {
        fprintf(1, format_args!("{display}\n"));
        return 0;
    }
    let fd = open(path, OpenFlags::RDONLY | OpenFlags::DIRECTORY, 0);
    if fd < 0 {
        fprintf(2, format_args!("ls: {display}: cannot open\n"));
        return 1;
    }
    let status = list(fd as usize);
    close(fd as usize);
    status
}
