// SPDX-License-Identifier: GPL-3.0-only
//! The signal model: the per-process state and the delivery decision
//! (docs/kernel/signal.md §2/§3/§5).

use alloc::vec::Vec;

pub const SIGINT: usize = 2;
pub const SIGQUIT: usize = 3;
pub const SIGILL: usize = 4;
pub const SIGKILL: usize = 9;
pub const SIGSEGV: usize = 11;
pub const SIGCHLD: usize = 17;
pub const SIGCONT: usize = 18;
pub const SIGSTOP: usize = 19;

/// `_NSIG`, as in 0.11's `signal.h`.
pub const NSIG: usize = 32;
/// Run the default action of the signal.
pub const SIG_DFL: usize = 0;
/// Ignore the signal.
pub const SIG_IGN: usize = 1;

/// Restart an interrupted syscall after the handler returns.
pub const SA_RESTART: u32 = 0x1000_0000;
/// Do not add the signal to its own mask while its handler runs.
pub const SA_NOMASK: u32 = 0x4000_0000;
/// Restore the default action after one delivery.
pub const SA_ONESHOT: u32 = 0x8000_0000;

/// One entry of the handler table, the ABI of docs/kernel/signal.md §4.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SigAction {
    pub handler: usize,
    pub mask: u32,
    pub flags: u32,
    pub restorer: usize,
}

impl SigAction {
    /// The default action: terminate (or ignore, or stop, see `default_action`).
    pub const fn new() -> Self {
        Self {
            handler: SIG_DFL,
            mask: 0,
            flags: 0,
            restorer: 0,
        }
    }
}

/// The default action a signal runs when its handler is `SIG_DFL`.
#[derive(Clone, Copy, PartialEq)]
pub enum DefaultAction {
    /// Terminate with `1 << (signo - 1)`.
    Terminate,
    /// Do nothing (`SIGCHLD`).
    Ignore,
    /// Stop the process (`SIGSTOP`).
    Stop,
    /// Resume a stopped process (`SIGCONT`).
    Continue,
}

/// The default action of `signo` (docs/kernel/signal.md §2).
pub fn default_action(signo: usize) -> DefaultAction {
    match signo {
        SIGCHLD => DefaultAction::Ignore,
        SIGSTOP => DefaultAction::Stop,
        SIGCONT => DefaultAction::Continue,
        _ => DefaultAction::Terminate,
    }
}

/// The pending word, the blocked word, the handler table and the stopped flag.
pub struct SignalState {
    pending: u32,
    blocked: u32,
    actions: [SigAction; NSIG],
    /// True while the process is stopped by `SIGSTOP`.
    pub stopped: bool,
    /// Threads parked because the process is stopped; their tids.
    pub stopped_tasks: Vec<usize>,
}

impl SignalState {
    /// A process that ignores nothing and blocks nothing.
    pub fn new() -> Self {
        Self {
            pending: 0,
            blocked: 0,
            actions: [SigAction::new(); NSIG],
            stopped: false,
            stopped_tasks: Vec::new(),
        }
    }

    /// The state a `fork` gives its child: no pending signals, the parent's mask
    /// and handler table.
    pub fn fork_from(&self) -> Self {
        Self {
            pending: 0,
            blocked: self.blocked,
            actions: self.actions,
            stopped: false,
            stopped_tasks: Vec::new(),
        }
    }

    /// `exec` keeps the mask and drops the handlers, whose addresses belong to
    /// the replaced image (docs/kernel/signal.md §3).
    pub fn reset_for_exec(&mut self) {
        self.pending = 0;
        self.actions = [SigAction::new(); NSIG];
        self.stopped = false;
        self.stopped_tasks.clear();
    }

    /// Raise `signo`; a blocked signal stays pending.
    pub fn raise(&mut self, signo: usize) {
        self.pending |= 1 << (signo - 1);
    }

    /// The pending word.
    pub fn pending(&self) -> u32 {
        self.pending
    }

    /// Take the lowest deliverable signal out of the pending word.
    pub fn take(&mut self) -> Option<usize> {
        let ready = self.pending & !self.blocked;
        if ready == 0 {
            return None;
        }
        let signo = ready.trailing_zeros() as usize + 1;
        self.pending &= !(1 << (signo - 1));
        Some(signo)
    }

    /// The blocked word.
    pub fn blocked(&self) -> u32 {
        self.blocked
    }

    /// Replace the blocked word; `SIGKILL` and `SIGSTOP` cannot be blocked.
    pub fn set_blocked(&mut self, mask: u32) -> u32 {
        let old = self.blocked;
        self.blocked = mask & !blocked_bit(SIGKILL) & !blocked_bit(SIGSTOP);
        old
    }

    /// The action installed for `signo`.
    pub fn action(&self, signo: usize) -> SigAction {
        self.actions[signo - 1]
    }

    /// Install `action` and return the previous one. `SIGKILL` and `SIGSTOP`
    /// have no entry to write: the caller refuses them.
    pub fn set_action(&mut self, signo: usize, mut action: SigAction) -> SigAction {
        let old = self.actions[signo - 1];
        // 0.11's mask merge: without SA_NOMASK the signal blocks itself.
        if action.flags & SA_NOMASK != 0 {
            action.mask = 0;
        } else {
            action.mask |= blocked_bit(signo);
        }
        self.actions[signo - 1] = action;
        old
    }

    /// Drop `SA_ONESHOT` back to the default action after a delivery.
    pub fn rearm(&mut self, signo: usize) {
        if self.actions[signo - 1].flags & SA_ONESHOT != 0 {
            self.actions[signo - 1].handler = SIG_DFL;
        }
    }

    /// Add the action mask to the blocked word while its handler runs.
    pub fn block_during_handler(&mut self, mask: u32) {
        self.blocked |= mask;
    }
}

/// The bit a signal number owns.
pub const fn blocked_bit(signo: usize) -> u32 {
    1 << (signo - 1)
}

/// True when `signo` names a signal the kernel accepts.
pub const fn valid(signo: usize) -> bool {
    signo >= 1 && signo < NSIG
}

/// True when `signo` can be caught: everything but `SIGKILL` and `SIGSTOP`.
pub const fn catchable(signo: usize) -> bool {
    signo != SIGKILL && signo != SIGSTOP
}

/// The exit code of a process terminated by `signo`, 0.11's `1 << (signr - 1)`.
pub const fn exit_code(signo: usize) -> i32 {
    1 << (signo - 1)
}

/// Handler frame written on the user stack (docs/kernel/signal.md §6).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SigFrame {
    /// Saved general-purpose registers `x0..x31`.
    pub x: [usize; 32],
    /// Interrupted user program counter.
    pub sepc: usize,
    /// Blocked signal mask before this delivery.
    pub blocked: u64,
}
