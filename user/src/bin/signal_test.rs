// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! The signal model of docs/kernel/signal.md: handlers, masks, the frame and the
//! error returns. Each case is independent; a failed one prints which broke.

#[macro_use]
extern crate user_lib;

use user_lib::signal::*;
use user_lib::{
    EFAULT, EINVAL, ESRCH, errno, fork, getpid, kill, sgetmask, sigaction, signal, ssetmask,
    waitpid,
};

const NAME: &str = "signal_test";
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

static mut LAST_SIGNAL: usize = 0;
static mut HANDLER_RUNS: usize = 0;
/// Handler nesting depth, and the deepest it reached.
static mut DEPTH: usize = 0;
static mut MAX_DEPTH: usize = 0;

/// Records the signal number it was called with.
extern "C" fn record(signum: usize) {
    unsafe {
        LAST_SIGNAL = signum;
        HANDLER_RUNS += 1;
    }
}

/// Records handler nesting: the depth reached and how many runs happened.
extern "C" fn probe(signum: usize) {
    unsafe {
        LAST_SIGNAL = signum;
        HANDLER_RUNS += 1;
        DEPTH += 1;
        if DEPTH > MAX_DEPTH {
            MAX_DEPTH = DEPTH;
        }
    }
    // Raise once, from inside the first run: with SA_NOMASK this re-enters,
    // under the default mask the bit waits until this handler returns.
    if unsafe { HANDLER_RUNS } == 1 {
        kill(getpid() as usize, SIGUSR1);
    }
    unsafe { DEPTH -= 1 };
}

/// The counters a fork copies; each child starts them from zero again.
fn reset_counters() {
    unsafe {
        HANDLER_RUNS = 0;
        LAST_SIGNAL = 0;
        DEPTH = 0;
        MAX_DEPTH = 0;
    }
}

/// Run `f` in a child process and return its exit code.
fn child_exit(f: fn()) -> i32 {
    let pid = fork();
    if pid == 0 {
        reset_counters();
        f();
        user_lib::exit(0);
    }
    let mut code = -1i32;
    assert_eq!(waitpid(pid as usize, &mut code) as usize, pid as usize);
    code
}

fn one_delivery() {
    let previous = signal(SIGUSR1, record as *const () as usize);
    if previous < 0 {
        user_lib::exit(90);
    }
    kill(getpid() as usize, SIGUSR1);
    user_lib::exit(unsafe { HANDLER_RUNS } as i32);
}

fn two_deliveries() {
    signal(SIGUSR1, record as *const () as usize);
    kill(getpid() as usize, SIGUSR1);
    kill(getpid() as usize, SIGUSR1);
}

fn repeated_action() {
    let action = SigAction::new(record as *const () as usize);
    sigaction(SIGUSR1, Some(&action), None);
    kill(getpid() as usize, SIGUSR1);
    kill(getpid() as usize, SIGUSR1);
    user_lib::exit(unsafe { HANDLER_RUNS } as i32);
}

fn blocked_then_unblocked() {
    let action = SigAction::new(record as *const () as usize);
    sigaction(SIGUSR1, Some(&action), None);
    ssetmask(1 << (SIGUSR1 - 1));
    kill(getpid() as usize, SIGUSR1);
    if unsafe { HANDLER_RUNS } != 0 {
        user_lib::exit(3);
    }
    ssetmask(0);
    if unsafe { HANDLER_RUNS } != 1 {
        user_lib::exit(4);
    }
}

/// Exit code the nesting cases use: depth in the high half, runs in the low.
fn depth_code() -> i32 {
    unsafe { (MAX_DEPTH as i32) * 16 + HANDLER_RUNS as i32 }
}

fn nested_under_default_mask() {
    let action = SigAction::new(probe as *const () as usize);
    sigaction(SIGUSR1, Some(&action), None);
    kill(getpid() as usize, SIGUSR1);
    user_lib::exit(depth_code());
}

fn nested_under_nomask() {
    let action = SigAction {
        handler: probe as *const () as usize,
        mask: 0,
        flags: SA_NOMASK,
        restorer: 0,
    };
    sigaction(SIGUSR1, Some(&action), None);
    kill(getpid() as usize, SIGUSR1);
    user_lib::exit(depth_code());
}
#[unsafe(no_mangle)]
pub fn main() -> i32 {
    let mut t = Tally::new();

    let action = SigAction::new(record as *const () as usize);
    t.check(
        "sigaction returns 0",
        sigaction(SIGUSR1, Some(&action), None) == 0,
    );
    t.check("kill returns 0", kill(getpid() as usize, SIGUSR1) == 0);
    t.check("the handler saw SIGUSR1", unsafe { LAST_SIGNAL } == SIGUSR1);
    t.check("one delivery", unsafe { HANDLER_RUNS } == 1);

    t.check(
        "signal() runs its handler once",
        child_exit(one_delivery) == 1,
    );

    unsafe { HANDLER_RUNS = 0 };
    t.check(
        "signal() is one-shot",
        child_exit(two_deliveries) == 1 << (SIGUSR1 - 1),
    );

    t.check(
        "a sigaction handler repeats",
        child_exit(repeated_action) == 2,
    );

    let old = ssetmask(0b10);
    t.check("ssetmask returns the old word", old == 0);
    t.check("sgetmask reads it back", sgetmask() == 0b10);
    ssetmask(0);
    t.check(
        "a blocked signal arrives after unblocking",
        child_exit(blocked_then_unblocked) == 0,
    );

    let mut queried = SigAction::default();
    t.check(
        "a NULL act queries",
        sigaction(SIGUSR2, None, Some(&mut queried)) == 0,
    );
    t.check("a fresh signal is SIG_DFL", queried.handler == SIG_DFL);
    let action = SigAction::new(record as *const () as usize);
    sigaction(SIGUSR2, Some(&action), None);
    sigaction(SIGUSR2, None, Some(&mut queried));
    t.check(
        "the query returns the handler",
        queried.handler == record as *const () as usize,
    );

    let action = SigAction::new(record as *const () as usize);
    t.check(
        "SIGKILL cannot be caught",
        sigaction(SIGKILL, Some(&action), None) == -1 && errno() == EINVAL,
    );
    t.check(
        "SIGSTOP cannot be caught",
        sigaction(SIGSTOP, Some(&action), None) == -1 && errno() == EINVAL,
    );
    t.check(
        "signal 32 is EINVAL",
        sigaction(32, Some(&action), None) == -1 && errno() == EINVAL,
    );
    t.check(
        "kill 32 is EINVAL",
        kill(getpid() as usize, 32) == -1 && errno() == EINVAL,
    );
    t.check(
        "kill of an unknown pid is ESRCH",
        kill(9999, 0) == -1 && errno() == ESRCH,
    );
    t.check("kill 0 on a live pid", kill(getpid() as usize, 0) == 0);

    // The wrapper takes a reference, so a bad address goes through the raw call.
    let raw: isize;
    unsafe {
        core::arch::asm!(
            "ecall",
            inlateout("a0") SIGUSR1 => raw,
            in("a1") 0x10usize,
            in("a2") 0usize,
            in("a7") 1044usize,
        );
    }
    t.check("a bad act pointer is EFAULT", raw == -(EFAULT as isize));

    // depth 1 and 2 runs: the recursive kill waited for the handler to return.
    t.check(
        "the default mask defers a nested kill",
        child_exit(nested_under_default_mask) == 1 * 16 + 2,
    );
    // depth 2 and 2 runs: SA_NOMASK let the handler re-enter.
    t.check(
        "SA_NOMASK nests",
        child_exit(nested_under_nomask) == 2 * 16 + 2,
    );

    // tp (x4) must survive handler delivery and restorer return unchanged.
    let tp_before: usize = 0x1234_5678_9abc_def0;
    let tp_after: usize;
    unsafe {
        core::arch::asm!("mv tp, {}", in(reg) tp_before);
    }
    let action = SigAction::new(record as *const () as usize);
    sigaction(SIGUSR1, Some(&action), None);
    kill(getpid() as usize, SIGUSR1);
    unsafe {
        core::arch::asm!("mv {}, tp", out(reg) tp_after);
    }
    t.check("tp survives signal handler", tp_after == tp_before);

    t.result()
}
