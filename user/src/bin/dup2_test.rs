// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

#[macro_use]
extern crate user_lib;

use user_lib::{OpenFlags, close, creat, dup, dup2, open, read, unlink, write};

/// Three dups grow the descriptor table past 5 so fd 5 is a nameable newfd.
/// Then: dup2 onto an open fd, write through it, bad oldfd, oldfd == newfd,
/// newfd beyond the table, the grow-by-one rule of docs/kernel/syscalls.md §5,
/// and independent vs shared file offsets across open and dup.
#[unsafe(no_mangle)]
pub fn main() -> i32 {
    assert!(dup(1) > 0);
    assert!(dup(1) > 0);
    assert!(dup(1) > 0);
    assert_eq!(dup2(1, 5), 5);
    let msg = b"dup2 to fd 5\n";
    assert_eq!(write(5, msg), msg.len() as isize);
    assert_eq!(close(5), 0);
    assert_eq!(dup2(42, 6), -1);
    assert_eq!(dup2(1, 1), 1);
    assert_eq!(dup2(1, 999), -1);
    assert_eq!(dup2(1, 6), 6);

    // Two opens keep independent offsets; dup shares the open-file offset.
    let fd = creat("d2_off\0", 0o666);
    assert!(fd >= 0);
    assert_eq!(write(fd as usize, b"abcdefgh"), 8);
    assert_eq!(close(fd as usize), 0);

    let a = open("d2_off\0", OpenFlags::RDONLY, 0);
    let b = open("d2_off\0", OpenFlags::RDONLY, 0);
    assert!(a >= 0 && b >= 0);
    let mut buf = [0u8; 2];
    assert_eq!(read(a as usize, &mut buf), 2);
    assert_eq!(&buf, b"ab");
    assert_eq!(read(b as usize, &mut buf), 2);
    assert_eq!(&buf, b"ab");
    assert_eq!(close(a as usize), 0);
    assert_eq!(close(b as usize), 0);

    let a = open("d2_off\0", OpenFlags::RDONLY, 0);
    let b = dup(a as usize);
    assert!(a >= 0 && b >= 0);
    assert_eq!(read(a as usize, &mut buf), 2);
    assert_eq!(&buf, b"ab");
    assert_eq!(read(b as usize, &mut buf), 2);
    assert_eq!(&buf, b"cd");
    assert_eq!(read(a as usize, &mut buf), 2);
    assert_eq!(&buf, b"ef");
    assert_eq!(close(a as usize), 0);
    assert_eq!(close(b as usize), 0);
    assert_eq!(unlink("d2_off\0"), 0);

    println!("Test dup2 OK!");
    0
}
