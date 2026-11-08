// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! SIGSTOP parks a process and SIGCONT resumes it; SIGKILL still kills a
//! stopped process (docs/kernel/signal.md §7).

#[macro_use]
extern crate user_lib;

use user_lib::signal::*;
use user_lib::{fork, get_time, kill, waitpid};

const NAME: &str = "sigstop_test";
/// The stop must be observable: the child sees at least this much time pass.
const MIN_STOP_MS: isize = 150;

struct Tally {
    passed: usize,
    total: usize,
}

impl Tally {
    const fn new() -> Self {
        Self {
            passed: 0,
            total: 0,
        }
    }

    fn check(&mut self, case: &str, ok: bool) {
        self.total += 1;
        if ok {
            self.passed += 1;
        } else {
            println!("{}: FAIL {}", NAME, case);
        }
    }

    fn result(&self) -> i32 {
        println!("{}: {}/{} passed", NAME, self.passed, self.total);
        if self.passed == self.total { 0 } else { 1 }
    }
}

/// Stop itself, then report how long the stop lasted through the exit code.
fn stop_and_measure() {
    let before = get_time();
    kill(getpid_or_zero(), SIGSTOP);
    let after = get_time();
    let stopped_ms = after - before;
    // Exit codes are 8 bits here, so report 100 for "long enough" and 50 otherwise.
    if stopped_ms >= MIN_STOP_MS {
        user_lib::exit(100);
    } else {
        println!("{}: the stop lasted {}ms", NAME, stopped_ms);
        user_lib::exit(50);
    }
}

fn getpid_or_zero() -> usize {
    user_lib::getpid() as usize
}

#[unsafe(no_mangle)]
pub fn main() -> i32 {
    let mut t = Tally::new();

    // A stopped child stays parked until SIGCONT arrives.
    let pid = fork();
    if pid == 0 {
        stop_and_measure();
    }
    user_lib::sleep(300);
    let mut code = 0;
    let early = user_lib::waitpid_nb(pid as usize, &mut code);
    t.check("a stopped child is not reaped", early == -1);
    kill(pid as usize, SIGCONT);
    assert_eq!(waitpid(pid as usize, &mut code) as usize, pid as usize);
    t.check("SIGCONT resumes the child", code == 100);

    // SIGKILL kills a stopped process.
    let pid = fork();
    if pid == 0 {
        kill(getpid_or_zero(), SIGSTOP);
        user_lib::exit(9);
    }
    user_lib::sleep(200);
    kill(pid as usize, SIGKILL);
    let mut code = 0;
    assert_eq!(waitpid(pid as usize, &mut code) as usize, pid as usize);
    t.check("SIGKILL kills a stopped child", code == 1 << (SIGKILL - 1));

    // SIGCONT is a no-op on a running process.
    let pid = fork();
    if pid == 0 {
        user_lib::sleep(100);
        user_lib::exit(0);
    }
    kill(pid as usize, SIGCONT);
    let mut code = 1;
    assert_eq!(waitpid(pid as usize, &mut code) as usize, pid as usize);
    t.check("SIGCONT on a running child changes nothing", code == 0);

    t.result()
}
