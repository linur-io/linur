// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! The init process: `/etc/rc` first, then the console shell
//! (docs/kernel/userland.md §8). init is pid 0, so its exit shuts the machine
//! down.

#[macro_use]
extern crate user_lib;

use user_lib::{exec, exit, fork, waitpid};

/// Fork a child that execs `sh` with `args` and return its exit status.
fn run_sh(args: &[&str]) -> i32 {
    let mut pointers: [*const u8; 4] = [core::ptr::null(); 4];
    for (index, arg) in args.iter().enumerate() {
        pointers[index] = arg.as_ptr();
    }
    let pid = fork();
    if pid == 0 {
        exec("/bin/sh\0", &pointers[..]);
        // exec only returns when the image did not load.
        exit(127);
    }
    let mut status = 0;
    waitpid(pid as usize, &mut status);
    status
}

#[unsafe(no_mangle)]
pub fn main() -> i32 {
    // A failing boot script must not stop the boot.
    run_sh(&["/bin/sh\0", "/etc/rc\0"]);
    let status = run_sh(&["/bin/sh\0"]);
    println!("init: shell exited {}", status);
    status
}
