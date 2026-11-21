// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! `echo [arg...]`: the arguments joined by one space, then a newline
//! (docs/kernel/userland.md §7).

#[macro_use]
extern crate user_lib;

#[unsafe(no_mangle)]
pub fn main(argc: usize, argv: &[&str]) -> i32 {
    for (index, arg) in argv.iter().enumerate().skip(1) {
        if index > 1 {
            print!(" ");
        }
        print!("{}", arg);
    }
    println!("");
    let _ = argc;
    0
}
