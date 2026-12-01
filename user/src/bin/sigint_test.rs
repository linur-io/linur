// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! Booted alone with a fed console (docs/kernel/signal.md §10): `^C` and `^\`
//! interrupt a blocked `read` with `EINTR`, and both handlers run.

#[macro_use]
extern crate user_lib;

use user_lib::signal::*;
use user_lib::{EINTR, errno, read, sigaction};

const NAME: &str = "sigint_test";

static mut LAST_SIGNAL: usize = 0;
static mut RUNS: usize = 0;

extern "C" fn record(signum: usize) {
    unsafe {
        LAST_SIGNAL = signum;
        RUNS += 1;
    }
}

/// One blocked read of the console; returns the signal that interrupted it.
fn interrupted_read() -> isize {
    let mut buf = [0u8; 8];
    let n = read(0, &mut buf);
    if n == -1 && errno() == EINTR {
        unsafe { LAST_SIGNAL as isize }
    } else {
        -1
    }
}

#[unsafe(no_mangle)]
pub fn main() -> i32 {
    let action = SigAction::new(record as *const () as usize);
    sigaction(SIGINT, Some(&action), None);
    sigaction(SIGQUIT, Some(&action), None);

    let first = interrupted_read();
    let second = interrupted_read();

    let restart_action = SigAction {
        handler: record as *const () as usize,
        mask: 0,
        flags: SA_RESTART,
        restorer: 0,
    };
    sigaction(SIGINT, Some(&restart_action), None);
    let mut buf = [0u8; 8];
    let n = read(0, &mut buf);
    let restarted = n == 3 && &buf[..3] == b"ok\n";

    let runs = unsafe { RUNS };
    println!("{}: signals {} and {}", NAME, first, second);
    println!("{}: {} handler runs, restarted={}", NAME, runs, restarted);
    let ok = first == SIGINT as isize && second == SIGQUIT as isize && restarted && runs == 3;
    if ok {
        println!("{}: 3/3 passed", NAME);
        0
    } else {
        println!("{}: 0/3 passed", NAME);
        1
    }
}
