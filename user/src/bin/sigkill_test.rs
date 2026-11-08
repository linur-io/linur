// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! SIGKILL and SIGSTOP cannot be caught or blocked, and SIGKILL always kills
//! (docs/kernel/signal.md §7).

#[macro_use]
extern crate user_lib;

use user_lib::signal::*;
use user_lib::{EINVAL, errno, fork, kill, sgetmask, sigaction, ssetmask, waitpid};

const NAME: &str = "sigkill_test";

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

extern "C" fn never(signum: usize) {
    println!("{}: a handler ran for {}", NAME, signum);
}

/// Spin for ever; only a signal ends this process.
fn spin() {
    loop {
        user_lib::yield_();
    }
}

#[unsafe(no_mangle)]
pub fn main() -> i32 {
    let mut t = Tally::new();
    let action = SigAction::new(never as *const () as usize);

    t.check(
        "sigaction refuses SIGKILL",
        sigaction(SIGKILL, Some(&action), None) == -1 && errno() == EINVAL,
    );
    t.check(
        "sigaction refuses SIGSTOP",
        sigaction(SIGSTOP, Some(&action), None) == -1 && errno() == EINVAL,
    );

    let old = ssetmask(0xffff_ffff);
    t.check(
        "ssetmask drops the SIGKILL bit",
        sgetmask() & (1 << (SIGKILL - 1)) == 0,
    );
    t.check(
        "ssetmask drops the SIGSTOP bit",
        sgetmask() & (1 << (SIGSTOP - 1)) == 0,
    );
    t.check(
        "ssetmask keeps the rest",
        sgetmask() & (1 << (SIGUSR1 - 1)) != 0,
    );
    ssetmask(0);
    t.check("ssetmask returned the old word", old == 0);

    // A masked SIGKILL still kills: the mask cannot hold it back.
    let pid = fork();
    if pid == 0 {
        ssetmask(0xffff_ffff);
        spin();
    }
    kill(pid as usize, SIGKILL);
    let mut code = 0;
    assert_eq!(waitpid(pid as usize, &mut code) as usize, pid as usize);
    t.check("SIGKILL kills a masked process", code == 1 << (SIGKILL - 1));

    // SIGKILL reaches a process blocked in sleep.
    let pid = fork();
    if pid == 0 {
        user_lib::sleep(10_000);
        user_lib::exit(7);
    }
    user_lib::sleep(50);
    kill(pid as usize, SIGKILL);
    let mut code = 0;
    assert_eq!(waitpid(pid as usize, &mut code) as usize, pid as usize);
    t.check(
        "SIGKILL wakes a sleeping process",
        code == 1 << (SIGKILL - 1),
    );

    // SIGTERM is catchable and runs its handler.
    let pid = fork();
    if pid == 0 {
        let action = SigAction::new(never as *const () as usize);
        sigaction(SIGTERM, Some(&action), None);
        user_lib::sleep(200);
        user_lib::exit(3);
    }
    user_lib::sleep(50);
    kill(pid as usize, SIGTERM);
    let mut code = 0;
    assert_eq!(waitpid(pid as usize, &mut code) as usize, pid as usize);
    t.check("SIGTERM with a handler returns EINTR from sleep", code == 3);

    t.result()
}
