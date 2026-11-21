// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! `ps`: the process table from the 1047 call (docs/kernel/userland.md §7).

extern crate alloc;

#[macro_use]
extern crate user_lib;

use alloc::vec;
use user_lib::{ProcInfo, getprocinfo};

#[unsafe(no_mangle)]
pub fn main(_argc: usize, _argv: &[&str]) -> i32 {
    let mut table = vec![
        ProcInfo {
            pid: 0,
            ppid: 0,
            state: 0,
            name: [0; 16]
        };
        64
    ];
    let count = getprocinfo(&mut table);
    if count < 0 {
        return 1;
    }
    println!("PID PPID STATE NAME");
    for info in table.iter().take(count as usize) {
        println!(
            "{:<4}{:<5}{} {}",
            info.pid,
            info.ppid,
            info.state as u8 as char,
            info.name_str()
        );
    }
    0
}
