// SPDX-License-Identifier: GPL-3.0-only
//! Signal numbers, `struct sigaction` and the libc wrappers
//! (docs/kernel/signal.md §4/§9).

use crate::syscall::{sys_sgetmask, sys_sigaction, sys_ssetmask};

pub const SIGHUP: usize = 1;
pub const SIGINT: usize = 2;
pub const SIGQUIT: usize = 3;
pub const SIGILL: usize = 4;
pub const SIGTRAP: usize = 5;
pub const SIGABRT: usize = 6;
pub const SIGIOT: usize = 6;
pub const SIGUNUSED: usize = 7;
pub const SIGFPE: usize = 8;
pub const SIGKILL: usize = 9;
pub const SIGUSR1: usize = 10;
pub const SIGSEGV: usize = 11;
pub const SIGUSR2: usize = 12;
pub const SIGPIPE: usize = 13;
pub const SIGALRM: usize = 14;
pub const SIGTERM: usize = 15;
pub const SIGSTKFLT: usize = 16;
pub const SIGCHLD: usize = 17;
pub const SIGCONT: usize = 18;
pub const SIGSTOP: usize = 19;
pub const SIGTSTP: usize = 20;
pub const SIGTTIN: usize = 21;
pub const SIGTTOU: usize = 22;

/// Run the default action of the signal.
pub const SIG_DFL: usize = 0;
/// Ignore the signal.
pub const SIG_IGN: usize = 1;

/// Accepted for 0.11 compatibility; a stopped child is never reported.
pub const SA_NOCLDSTOP: u32 = 1;
/// Restart an interrupted syscall after the handler returns.
pub const SA_RESTART: u32 = 0x1000_0000;
/// Do not add the signal to its own mask while its handler runs.
pub const SA_NOMASK: u32 = 0x4000_0000;
/// Restore the default action after one delivery.
pub const SA_ONESHOT: u32 = 0x8000_0000;

/// The kernel's `struct sigaction` (docs/kernel/signal.md §4).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SigAction {
    pub handler: usize,
    pub mask: u32,
    pub flags: u32,
    pub restorer: usize,
}

impl SigAction {
    /// An action with the default mask, no flags and no restorer.
    pub const fn new(handler: usize) -> Self {
        Self {
            handler,
            mask: 0,
            flags: 0,
            restorer: 0,
        }
    }

    /// The default action.
    pub const fn default() -> Self {
        Self::new(SIG_DFL)
    }
}

/// The restorer every action installed without one gets (docs/kernel/signal.md §6).
pub fn default_restorer() -> usize {
    __restore_sig as *const () as usize
}

core::arch::global_asm!(include_str!("signal.S"));

unsafe extern "C" {
    fn __restore_sig();
}

/// Install or query the action of `signum`; returns 0 or -1 with `errno` set.
pub fn sigaction(signum: usize, act: Option<&SigAction>, old: Option<&mut SigAction>) -> isize {
    let mut action = act.copied();
    if let Some(action) = action.as_mut()
        && action.restorer == 0
    {
        action.restorer = default_restorer();
    }
    let act_ptr = action
        .as_ref()
        .map_or(core::ptr::null(), |action| action as *const SigAction);
    let old_ptr = old.map_or(core::ptr::null_mut(), |old| old as *mut SigAction);
    sys_sigaction(signum, act_ptr, old_ptr)
}

/// 0.11's one-shot install: `SA_ONESHOT | SA_NOMASK`, with the libc restorer.
///
/// Returns the previous handler, or -1 with `errno` set.
pub fn signal(signum: usize, handler: usize) -> isize {
    let action = SigAction {
        handler,
        mask: 0,
        flags: SA_ONESHOT | SA_NOMASK,
        restorer: default_restorer(),
    };
    let mut old = SigAction::default();
    if sigaction(signum, Some(&action), Some(&mut old)) < 0 {
        -1
    } else {
        old.handler as isize
    }
}

/// Read the blocked word.
pub fn sgetmask() -> isize {
    sys_sgetmask()
}

/// Replace the blocked word; returns the previous one.
pub fn ssetmask(mask: u32) -> isize {
    sys_ssetmask(mask)
}
