// SPDX-License-Identifier: GPL-3.0-only
mod context;
mod id;
mod manager;
mod process;
mod processor;
pub mod signal;
mod switch;
#[allow(clippy::module_inception)]
mod task;

use self::id::TaskUserRes;
use crate::board;
use crate::fs::{Cred, lookup, read_all, root};
use crate::mm::copy_to_user;
use crate::timer::remove_timer;
use alloc::{sync::Arc, vec::Vec};
use lazy_static::*;
use manager::fetch_task;
pub use process::ProcessControlBlock;
use signal::{SA_RESTART, SIG_DFL, SIG_IGN, SIGSEGV, SigFrame};
use switch::__switch;

pub use context::TaskContext;
pub use id::{IDLE_PID, KernelStack, PidHandle, kstack_alloc, pid_alloc};
pub use manager::{
    add_task, pid_processes, pid2process, remove_from_pid2process, remove_task, wakeup_task,
};
pub use processor::{
    current_process, current_task, current_trap_cx, current_trap_cx_user_va, current_user_token,
    run_tasks, schedule, take_current_task,
};
pub use signal::{DefaultAction, SignalState, exit_code};
pub use task::{TaskControlBlock, TaskStatus};

/// Deschedule the current task; it pays one stride before it can be picked
/// again, so equally weighted runnable tasks take turns.
pub fn suspend_current_and_run_next() {
    // There must be an application running.
    let task = take_current_task().unwrap();
    task.charge_stride();

    // ---- access current TCB exclusively
    let mut task_inner = task.inner_exclusive_access();
    let task_cx_ptr = &mut task_inner.task_cx as *mut TaskContext;
    // Change status to Ready
    task_inner.task_status = TaskStatus::Ready;
    drop(task_inner);
    // ---- release current TCB

    // push back to ready queue.
    add_task(task);
    // jump to scheduling cycle
    schedule(task_cx_ptr);
}

pub fn block_current_and_run_next() {
    let task = take_current_task().unwrap();
    let mut task_inner = task.inner_exclusive_access();
    let task_cx_ptr = &mut task_inner.task_cx as *mut TaskContext;
    task_inner.task_status = TaskStatus::Blocked;
    drop(task_inner);
    schedule(task_cx_ptr);
}

/// Exit the current 'Running' task and run the next task in task list.
pub fn exit_current_and_run_next(exit_code: i32) {
    let task = take_current_task().unwrap();
    let mut task_inner = task.inner_exclusive_access();
    let process = task.process.upgrade().unwrap();
    let tid = task_inner.res.as_ref().unwrap().tid;
    // record exit code
    task_inner.exit_code = Some(exit_code);
    task_inner.res = None;
    // here we do not remove the thread since we are still using the kstack
    // it will be deallocated when sys_waittid is called
    drop(task_inner);
    drop(task);
    // however, if this is the main thread of current process
    // the process should terminate at once
    if tid == 0 {
        let pid = process.getpid();
        if pid == IDLE_PID {
            println!(
                "[kernel] Idle process exit with exit_code {} ...",
                exit_code
            );
            board::exit(if exit_code != 0 { 1 } else { 0 });
        }
        remove_from_pid2process(pid);
        let mut process_inner = process.inner_exclusive_access();
        // mark this process as a zombie process
        process_inner.is_zombie = true;
        // record exit code of main process
        process_inner.exit_code = exit_code;

        {
            // move all child processes under init process
            let mut initproc_inner = INITPROC.inner_exclusive_access();
            for child in process_inner.children.iter() {
                child.inner_exclusive_access().parent = Some(Arc::downgrade(&INITPROC));
                initproc_inner.children.push(child.clone());
            }
        }

        // deallocate user res (including tid/trap_cx/ustack) of all threads
        // it has to be done before we dealloc the whole memory_set
        // otherwise they will be deallocated twice
        let mut recycle_res = Vec::<TaskUserRes>::new();
        for task in process_inner.tasks.iter().filter(|t| t.is_some()) {
            let task = task.as_ref().unwrap();
            // if other tasks are Ready in TaskManager or waiting for a timer to be
            // expired, we should remove them.
            //
            // Mention that we do not need to consider Mutex/Semaphore since they
            // are limited in a single process. Therefore, the blocked tasks are
            // removed when the PCB is deallocated.
            remove_inactive_task(Arc::clone(task));
            let mut task_inner = task.inner_exclusive_access();
            if let Some(res) = task_inner.res.take() {
                recycle_res.push(res);
            }
        }
        // dealloc_tid and dealloc_user_res require access to PCB inner, so we
        // need to collect those user res first, then release process_inner
        // for now to avoid deadlock/double borrow problem.
        drop(process_inner);
        recycle_res.clear();

        let mut process_inner = process.inner_exclusive_access();
        process_inner.children.clear();
        // deallocate other data in user space i.e. program code/data section
        process_inner.memory_set.recycle_data_pages();
        // drop file descriptors
        process_inner.fd_table.clear();
        // Remove all tasks except for the main thread itself.
        // This is because we are still using the kstack under the TCB
        // of the main thread. This TCB, including its kstack, will be
        // deallocated when the process is reaped via waitpid.
        while process_inner.tasks.len() > 1 {
            process_inner.tasks.pop();
        }
    }
    drop(process);
    // we do not have to save task context
    let mut _unused = TaskContext::zero_init();
    schedule(&mut _unused as *mut _);
}

lazy_static! {
    pub static ref INITPROC: Arc<ProcessControlBlock> = {
        let inode = lookup(&root(), "initproc", Cred::ROOT).unwrap();
        let v = read_all(inode.inode());
        ProcessControlBlock::new(v.as_slice())
    };
}

pub fn add_initproc() {
    let _initproc = INITPROC.clone();
}

/// Count one dispatched syscall against the calling task.
pub fn record_syscall(syscall_id: usize) {
    current_task().unwrap().record_syscall(syscall_id);
}

/// How many times the calling task has called `syscall_id`.
pub fn syscall_count(syscall_id: usize) -> isize {
    current_task().unwrap().syscall_count(syscall_id)
}

/// True when the current process holds a signal it may receive now.
pub fn signal_pending() -> bool {
    current_process().inner_exclusive_access().signals.pending() != 0
}

/// Raise `signo` on the current process; blocked signals stay pending.
pub fn raise_signal(signo: usize) {
    current_process()
        .inner_exclusive_access()
        .signals
        .raise(signo);
}

/// Deliver at most one pending signal before the return to user mode
/// (docs/kernel/signal.md §5). When a syscall returned `EINTR`, `interrupted_a0`
/// holds its original `a0` so an `SA_RESTART` handler can re-run `ecall`.
pub fn deliver_signals(interrupted_a0: Option<usize>) {
    loop {
        let process = current_process();
        if process.inner_exclusive_access().signals.stopped {
            park_for_stop(&process);
            drop(process);
            continue;
        }
        let Some(signo) = process.inner_exclusive_access().signals.take() else {
            return;
        };
        let action = process.inner_exclusive_access().signals.action(signo);
        match action.handler {
            SIG_IGN => {}
            SIG_DFL => match signal::default_action(signo) {
                DefaultAction::Ignore => {}
                DefaultAction::Continue => resume_process(&process),
                DefaultAction::Stop => {
                    process.inner_exclusive_access().signals.stopped = true;
                    park_for_stop(&process);
                }
                DefaultAction::Terminate => {
                    // The Arc must go before the diverging exit: a live clone in
                    // this frame would keep the dead process from being reaped.
                    drop(process);
                    println!("[kernel] killed by signal {}", signo);
                    exit_current_and_run_next(exit_code(signo));
                    return;
                }
            },
            handler => {
                if let Some(orig_a0) = interrupted_a0
                    && action.flags & SA_RESTART != 0
                {
                    let cx = current_trap_cx();
                    cx.sepc -= 4;
                    cx.x[10] = orig_a0;
                }
                process.inner_exclusive_access().signals.rearm(signo);
                if !build_frame(&process, signo, handler, action.mask) {
                    // No usable stack for a frame: the process dies with SIGSEGV.
                    // The Arc goes before the diverging exit, or the dead process
                    // could never be reaped.
                    drop(process);
                    println!("[kernel] killed by signal {}", SIGSEGV);
                    exit_current_and_run_next(exit_code(SIGSEGV));
                }
                return;
            }
        }
    }
}

/// Clear the stop flag and wake every parked thread.
fn resume_process(process: &Arc<ProcessControlBlock>) {
    let mut inner = process.inner_exclusive_access();
    inner.signals.stopped = false;
    let parked = core::mem::take(&mut inner.signals.stopped_tasks);
    drop(inner);
    for tid in parked {
        let task = process.inner_exclusive_access().get_task(tid);
        wakeup_task(task);
    }
}

/// Park the calling thread until the process is resumed.
fn park_for_stop(process: &Arc<ProcessControlBlock>) {
    let tid = current_task()
        .unwrap()
        .inner_exclusive_access()
        .res
        .as_ref()
        .unwrap()
        .tid;
    {
        let mut inner = process.inner_exclusive_access();
        if !inner.signals.stopped_tasks.contains(&tid) {
            inner.signals.stopped_tasks.push(tid);
        }
    }
    block_current_and_run_next();
}
pub fn remove_inactive_task(task: Arc<TaskControlBlock>) {
    remove_task(Arc::clone(&task));
    remove_timer(Arc::clone(&task));
}
/// Write the handler frame on the user stack and point the trap context at the
/// handler (docs/kernel/signal.md §6).
fn build_frame(
    process: &Arc<ProcessControlBlock>,
    signo: usize,
    handler: usize,
    mask: u32,
) -> bool {
    let token = process.inner_exclusive_access().memory_set.token();
    let cx = current_trap_cx();
    let top = (cx.x[2].wrapping_sub(core::mem::size_of::<SigFrame>())) & !0xf;
    let frame = SigFrame {
        x: cx.x,
        sepc: cx.sepc,
        blocked: cx_blocked(process) as u64,
    };
    let bytes = unsafe {
        core::slice::from_raw_parts(
            (&frame as *const SigFrame) as *const u8,
            core::mem::size_of::<SigFrame>(),
        )
    };
    if copy_to_user(token, top as *mut u8, bytes).is_err() {
        return false;
    }
    cx.x[2] = top;
    cx.sepc = handler;
    cx.x[1] = process
        .inner_exclusive_access()
        .signals
        .action(signo)
        .restorer;
    cx.x[10] = signo;
    process
        .inner_exclusive_access()
        .signals
        .block_during_handler(mask);
    true
}

/// The blocked word the restorer restores.
fn cx_blocked(process: &Arc<ProcessControlBlock>) -> u32 {
    process.inner_exclusive_access().signals.blocked()
}
