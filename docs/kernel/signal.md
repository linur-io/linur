# linur — signals (M3.2)

Status: interface contract for M3.2. Read with `spec/02` (M3.2), `spec/01` §3/§4/§5,
`spec/03` §4/§8, `docs/kernel/syscall.md` §1–§3, `docs/kernel/errno.md` §6,
`docs/kernel/trap.md`-free: the trap path is described here, and
`docs/kernel/tty.md` §5/§7/§9.

M3.2 replaces the five-bit forward-only mask inherited from the lab with the
0.11 signal model: 1–22 numbered signals, a pending word, a blocked word, a
handler per signal, a frame on the user stack and a restorer in the user
library. `^C` now reaches a program instead of terminating it behind its back,
and `SIGKILL`/SIGSTOP behave differently from the catchable signals.

The trap return path is the only delivery point, as in 0.11. `sigreturn`
(1048) restores the interrupted context and blocked mask atomically in the
kernel; there is no kernel-space altstack.

## 1. Scope

In: signal numbers and names; the per-process pending/blocked words and the
handler table; `sigaction`, `sgetmask`, `ssetmask`; delivery on the return to
user mode; the user-stack frame and the restorer; the default actions and the
exit code; `SIGKILL`, `SIGSTOP`, `SIGCONT`; `kill` over real numbers;
`EINTR` from the console read and from `sleep`; the libc wrappers; the tests.

Out: generating `SIGCHLD` on a child exit (M3.5 adds it with the process
groups; until then the default action, ignore, is the whole behaviour);
`SIGPIPE` (M6.2); `alarm`, `pause` and `SIGALRM` (M3.5); `sigsuspend`,
`sigpending`, `sigaltstack` and the `how` argument of `sigprocmask` (0.11 has
none of these in its syscall table — its `signal.h` declares some of them and
the kernel does not implement them); job control and `^Z` (M3.5, and 0.11 never
wired it); `WUNTRACED` and stopped-child reporting (M6.1); core dumps; real-time
signals; per-thread masks; floating-point state in the frame.

## 2. Numbers and names

`_NSIG` is 32, as in 0.11's `signal.h`. A signal number `n` owns bit `n - 1`;
bit 0 and bit 31 are never raised. Numbers 1–22 have the 0.11 names and the
default action in the table; 23–31 are accepted by `sigaction` and by `kill`
but have no name, and terminate the process when their default action runs.
32 and above are `EINVAL`.

| # | name | default action | # | name | default action |
|---|---|---|---|---|---|
| 1 | `SIGHUP` | terminate | 12 | `SIGUSR2` | terminate |
| 2 | `SIGINT` | terminate | 13 | `SIGPIPE` | terminate |
| 3 | `SIGQUIT` | terminate | 14 | `SIGALRM` | terminate |
| 4 | `SIGILL` | terminate | 15 | `SIGTERM` | terminate |
| 5 | `SIGTRAP` | terminate | 16 | `SIGSTKFLT` | terminate |
| 6 | `SIGABRT` (also `SIGIOT`) | terminate | 17 | `SIGCHLD` | ignore |
| 7 | `SIGUNUSED` | terminate | 18 | `SIGCONT` | continue |
| 8 | `SIGFPE` | terminate | 19 | `SIGSTOP` | stop |
| 9 | `SIGKILL` | terminate, uncatchable | 20 | `SIGTSTP` | terminate |
| 10 | `SIGUSR1` | terminate | 21 | `SIGTTIN` | terminate |
| 11 | `SIGSEGV` | terminate | 22 | `SIGTTOU` | terminate |

Terminate means `exit(1 << (n - 1))`, 0.11's `do_exit(1 << (signr - 1))`.
`SIGKILL` is always that, whatever the handler table says. `SIGSTOP` always
stops. `SIGCONT` resumes a stopped process and is otherwise ignored.

## 3. State

`os/src/task/signal.rs` owns the model; the state lives in
`ProcessControlBlockInner`:

```rust
pub struct SignalState {
    /// Signals raised and not yet delivered, one bit per signal.
    pending: u32,
    /// Signals the process refuses to receive now.
    blocked: u32,
    /// One action per signal number, indexed by `signum - 1`.
    actions: [SigAction; 32],
    /// True while the process is stopped by `SIGSTOP`.
    stopped: bool,
    /// Threads parked because the process is stopped; their tids.
    stopped_tasks: Vec<usize>,
}

pub struct SigAction {
    handler: usize,
    mask: u32,
    flags: u32,
    restorer: usize,
}
```

`handler` is `SIG_DFL` (0) or `SIG_IGN` (1) or a user address. Every thread of a
process shares this state: signals are process-directed, as in 0.11, which has
no threads at all.

`fork` gives the child `pending = 0`, the parent's `blocked` and `actions`, and
`stopped = false` (0.11's `copy_process` copies `sigaction` and `blocked`).
`exec` clears `pending`, resets every `actions` entry to `SIG_DFL`, keeps
`blocked` and clears `stopped`. The reset is a deliberate difference from 0.11,
which keeps handlers across `exec`: a handler address from the old image is
stale once the new one is loaded.

## 4. System calls

Numbers follow `docs/kernel/syscall.md` §1: 1044–1046 are extensions because
0.11's `sigaction`/`sgetmask`/`ssetmask` do not exist on riscv64 Linux, and
0.11's own numbers collide with linur's table (0.11's 48 is `access` here).

| number | call | arguments | success | errors |
|---|---|---|---|---|
| 129 | `kill` | `pid`, `signum` | 0 | `ESRCH`, `EINVAL` |
| 1044 | `sigaction` | `signum`, `act`, `oldact` | 0 | `EINVAL`, `EFAULT` |
| 1045 | `sgetmask` | — | the blocked word | — |
| 1046 | `ssetmask` | `mask` | the previous blocked word | — |
| 1048 | `sigreturn` | — | interrupted `a0` | `SIGSEGV` on invalid frame |

`kill(pid, 0)` only tests that the process exists. `pid` must be positive;
negative pids name process groups and arrive with M3.5. `signum` 32 and above
is `EINVAL`; an unknown pid is `ESRCH`.

`sigaction(signum, act, oldact)` copies `act` in when it is not NULL and copies
the old action out when `oldact` is not NULL. Both pointers go through the
fault-safe copy layer, so a bad address is `EFAULT`. `signum` is 1–31;
`SIGKILL` and `SIGSTOP` are `EINVAL` because neither can be caught. The
installed action gets 0.11's mask merge (`kernel/signal.c` `sys_sigaction`):
with `SA_NOMASK` the mask is cleared, otherwise the signal's own bit is added.
The NULL `act` query is an addition to 0.11, which has no such branch.

`sgetmask` returns `blocked`. `ssetmask` stores `mask` with the `SIGKILL` and
`SIGSTOP` bits cleared, so neither can be blocked, and returns the old word.

The ABI structure is 0.11's, with 8-byte pointers:

```text
offset 0   handler   8 bytes   usize
offset 8   mask      4 bytes   u32
offset 12  flags     4 bytes   u32
offset 16  restorer  8 bytes   usize
size 24
```

The flag values are 0.11's / Linux's: `SA_NOCLDSTOP` 1 (accepted and unused,
because a stopped child is never reported), `SA_RESTART` 0x1000_0000,
`SA_NOMASK` 0x4000_0000, `SA_ONESHOT` 0x8000_0000.

## 5. Delivery

The tail of `trap_handler` in `os/src/trap/mod.rs` calls
`task::deliver_signals()` before `trap_return()`, so delivery covers every
syscall, every timer tick and every exception. One signal is delivered per
return:

1. If the process is stopped, only `SIGKILL` acts (it terminates); every other
   pending signal waits, and the thread parks.
2. Otherwise take `pending & !blocked` and deliver the lowest set bit. The bit
   is cleared before the action runs, so a signal raised during its own handler
   is a new delivery.
3. `SIG_IGN` discards the signal. `SIG_DFL` runs the default action of §2.
   A handler builds a frame (§6) and returns to user mode at the handler.
   `SA_ONESHOT` rewrites the action to `SIG_DFL` first.

A process that terminates this way prints `[kernel] killed by signal <n>` and
exits with `1 << (n - 1)`; `waitpid` sees that number.

The `SIGINT` and `SIGQUIT` raised by the console read (§8) enter the same
pending word, so they are delivered by this path like any other signal.

## 6. The handler frame

The kernel writes `SigFrame` (`os/src/task/signal.rs`) at
`(sp - size_of::<SigFrame>()) & !0xf`, then points the trap context at the
handler:

```text
offset 0     x[0..32]   32 * 8 = 256   the interrupted general registers, x0 included
offset 256   sepc       8              the interrupted program counter
offset 264   blocked    8              the blocked word before this delivery
size 272
```

Immediately before the return to user mode:

* `x[2]` (sp) is the frame address,
* `sepc` is `action.handler`,
* `x[1]` (ra) is `action.restorer`,
* `x[10]` (a0) is the signal number,
* every other register is the interrupted value,
* `blocked |= action.mask` after the frame is written, so the handler runs with
  the mask the action asks for.

If the frame cannot be written (a stack overflow, an unmapped page), the
process terminates with `SIGSEGV`: there is no stack to run a handler on.

The restorer is a user address, taken from `sa_restorer` and not validated by
the kernel; returning to a bad address faults in user mode and kills the
process. `user/src/signal.S` provides `__restore_sig`, which invokes
`sigreturn` (1048), and the libc wrappers install it whenever the caller passes
0. `sys_sigreturn` reads `SigFrame` from `sp` via `copy_from_user` (killing
the process with `SIGSEGV` if unreadable), restores `x[0..32]` (including `sp`
and `tp`), restores `sepc`, and restores `blocked` before returning to user
mode.

`x0` is architecturally zero; `os/src/trap/trap.S` saves and restores `x1` and
`x3`–`x31` (including `tp` / `x4`). No floating-point register is saved:
`sstatus.FS` is never enabled, the user ABI does not use the FPU, and a frame
would only carry zeros.

## 7. `SIGKILL`, `SIGSTOP` and `SIGCONT`

`SIGKILL` cannot be caught, ignored or blocked: `sigaction` returns
`EINVAL`, `ssetmask` drops its bit, and delivery terminates whatever the
action table says. A process blocked in `sleep` is woken (its timer entry is
removed) so it can reach the delivery point; a stopped process is resumed for
the same reason.

`SIGSTOP` cannot be caught or blocked either. Delivery sets
`stopped = true`, the thread registers its tid in `stopped_tasks` and
`block_current_and_run_next()`, so it is not in the ready set until resumed.
Every other thread parks at its own return to user mode. A thread inside a
blocking call stops only after that call returns.

`SIGCONT` clears `stopped`, wakes every tid in `stopped_tasks` and clears the
list. `waitpid` does not report a stopped child: `WUNTRACED` is M6.1.

## 8. Interrupting a blocking call

Two calls return `EINTR` when a deliverable signal is pending:

* the console `read`, when ISIG sees `^C` or `^\`;
* `sleep`, after it is woken; if the wake came from `kill` the timer entry is
  gone and the call returns `EINTR` instead of 0.

When a syscall returns `EINTR` and the delivered handler has `SA_RESTART` set,
`deliver_signals` rewinds `sepc` by 4 and restores the original `a0` before
writing `SigFrame`, so returning from the handler re-executes `ecall` instead of
returning `EINTR`.

`kill` wakes a task blocked in `sleep` by removing its timer entry
(`timer::remove_timer` now reports whether it found one) and putting the task
back on the ready set. A task blocked on a mutex, semaphore or condition
variable is not woken: those waits are the lab's extension (DELTA F5) and a
signal reaching them is delayed until the object wakes the task. This is
recorded here so the difference from 0.11's interruptible sleeps is not silent.

## 9. The libc layer

`user/src/signal.rs` holds the constants and the wrappers; the kernel sees only
1044–1046 and `kill`.

* `signal(signum, handler)` installs `{ handler, 0, SA_ONESHOT | SA_NOMASK, __restore_sig }`
  and returns the previous handler, or -1 with `errno` set. One delivery
  restores `SIG_DFL`, 0.11's one-shot `signal`.
* `sigaction(signum, act, oldact)` takes `Option<&SigAction>` in Rust, fills a 0
  restorer with `__restore_sig`, and calls 1044.
* `sgetmask()` and `ssetmask(mask)` are the 1045/1046 wrappers.
* `kill(pid, signum)` keeps its name and now takes a real signal number.

The user library exports the names of §2 as `usize` constants and `SIG_DFL`/
`SIG_IGN` as 0/1, replacing the five-bit `SignalFlags` type.

## 10. Tests

Three programs join `usertests` (`SUCC_TESTS`, expected exit 0), so the suite
goes from 77 to 80 cases:

| program | proves |
|---|---|
| `signal_test` | a handler runs with the signal number; `signal()` is one-shot (second delivery kills with 512); `sigaction` repeats; `SA_NOMASK` nests and the default mask defers; `sgetmask`/`ssetmask` round-trip; a blocked signal stays pending and arrives after unblocking; the NULL query; the error codes; registers and sp survive a handler (inline assembly writes t3/t4/t5 and reads them back) |
| `sigkill_test` | `sigaction(SIGKILL)` is `EINVAL`; `ssetmask` cannot set the `SIGKILL` or `SIGSTOP` bit; a child killed by `SIGKILL` is reaped with 256 |
| `sigstop_test` | a child that stops itself observes a gap of at least 150 ms before `SIGCONT`; `SIGKILL` still kills a stopped child (`waitpid` 256) |

`user/src/bin/sigint_test.rs` boots alone with a fed console
(`make -C os test TEST=sigint_test`), like `tty_test`: it installs `SIGINT` and
`SIGQUIT` handlers, blocks in `read`, and the feed is `0x03`, `0x1c`, then
`0x03` followed by `ok\n` under `SA_RESTART`. The first two reads return
`-EINTR`, the third restarts after the handler and returns `ok\n`, all three
handlers run, and the program prints `sigint_test: 3/3 passed` and exits 0.
`scripts/verify.sh` asserts the exit status 0 and this marker, and
`verify/report.json` records it in `signals`.

The suite's `FAIL_TESTS` move to the new exit codes: `SIGSEGV` 1024, `SIGILL`
8, `SIGABRT` 32.

## 11. Deliberately not in M3.2

Hardware faults do not reach a handler: a load/store/instruction fault and an
illegal instruction terminate with `SIGSEGV`/`SIGILL` directly, as 0.11's
`do_no_page` kills. A `SIGSEGV` handler only sees a signal sent with `kill`.

`SIGCHLD` is never generated. `SIGPIPE` waits for M6.2. `alarm`, `pause`,
`SIGALRM` and the session and process-group signals wait for M3.5. Job control,
`^Z`, `SIGTSTP`/`SIGTTIN`/`SIGTTOU` semantics and stopped-child reporting wait
for M3.5/M6.1. `sigsuspend`, `sigpending`, `sigaltstack` and the `how`
argument of `sigprocmask` are absent: 0.11 has no such syscalls. Core dumps,
real-time signals, per-thread masks and floating-point state in the frame are
absent too. The signal state survives `fork` and is reset by `exec` as §3 says;
a handler installed in the parent therefore does not run in the child after
`exec`.
