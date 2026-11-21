// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! Copy one regular file (docs/kernel/userland.md §7).

extern crate alloc;

#[path = "common/destination.rs"]
mod destination;

use user_lib::console::{fprintf, path_error};
use user_lib::{ENOENT, OpenFlags, S_IFMT, S_IFREG, Stat, errno, fstat, open, read, stat, write};

#[unsafe(no_mangle)]
pub fn main(argc: usize, argv: &[&str]) -> i32 {
    if argc != 3 {
        fprintf(2, format_args!("usage: cp <src> <dst>\n"));
        return 1;
    }
    let [src, dst] = [argv[1], argv[2]];
    let source = open(src, OpenFlags::RDONLY, 0);
    if source < 0 {
        return path_error("cp", src);
    }
    let source = source as usize;
    let mut source_info = Stat::default();
    if fstat(source, &mut source_info) < 0 {
        return path_error("cp", src);
    }
    if source_info.mode & S_IFMT != S_IFREG {
        fprintf(2, format_args!("cp: {src}: not a regular file\n"));
        return 1;
    }
    let Ok(target) = destination::resolve(src, dst) else {
        return path_error("cp", dst);
    };
    let target_name = target.trim_end_matches('\0');
    let mut target_info = Stat::default();
    let exists = stat(&target, &mut target_info) >= 0;
    if !exists && errno() != ENOENT {
        return path_error("cp", &target);
    }
    if exists {
        if target_info.mode & S_IFMT != S_IFREG {
            fprintf(2, format_args!("cp: {target_name}: not a regular file\n"));
            return 1;
        }
        if source_info.dev == target_info.dev && source_info.ino == target_info.ino {
            fprintf(
                2,
                format_args!("cp: {src} and {target_name} are the same file\n"),
            );
            return 1;
        }
    }
    // shortcut: the target path must stay stable until open, until truncating by fd is available.
    let flags = if exists {
        OpenFlags::WRONLY | OpenFlags::TRUNC
    } else {
        OpenFlags::CREATE | OpenFlags::EXCL | OpenFlags::WRONLY
    };
    let output = open(&target, flags, 0o666);
    if output < 0 {
        return path_error("cp", &target);
    }
    let output = output as usize;
    let mut buffer = [0u8; 512];
    loop {
        let len = read(source, &mut buffer);
        if len < 0 {
            return path_error("cp", src);
        }
        if len == 0 {
            break;
        }
        let mut written = 0;
        while written < len as usize {
            let count = write(output, &buffer[written..len as usize]);
            if count < 0 {
                return path_error("cp", &target);
            }
            if count == 0 {
                fprintf(
                    2,
                    format_args!("cp: {target_name}: write made no progress\n"),
                );
                return 1;
            }
            written += count as usize;
        }
    }
    0
}
