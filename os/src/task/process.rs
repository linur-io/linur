// SPDX-License-Identifier: GPL-3.0-only
use super::TaskControlBlock;
use super::id::RecycleAllocator;
use super::manager::insert_into_pid2process;
use super::{PidHandle, TaskStatus, pid_alloc};
use super::{SignalState, add_task};
use crate::config::USER_STACK_SIZE;
use crate::drivers::tty::TtyFile;
use crate::fs::{Dentry, FileDescriptor, root};
use crate::mm::{KERNEL_SPACE, MemorySet, copy_to_user};
use crate::sync::{Condvar, Mutex, Semaphore, UPSafeCell};
use crate::trap::{TrapContext, trap_handler};
use alloc::string::String;
use alloc::sync::{Arc, Weak};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefMut;

/// One row of the process table (docs/kernel/userland.md §2).
#[repr(C)]
pub struct ProcInfo {
    pub pid: u32,
    pub ppid: u32,
    /// The state letter: b'R', b'S', b'T' or b'Z'.
    pub state: u32,
    /// The process name, NUL-padded.
    pub name: [u8; 16],
}

pub struct ProcessControlBlock {
    // immutable
    pub pid: PidHandle,
    // mutable
    inner: UPSafeCell<ProcessControlBlockInner>,
}

pub struct ProcessControlBlockInner {
    pub is_zombie: bool,
    /// The program name `ps` reports, NUL-padded (docs/kernel/userland.md §3).
    pub name: [u8; 16],
    pub memory_set: MemorySet,
    pub parent: Option<Weak<ProcessControlBlock>>,
    pub children: Vec<Arc<ProcessControlBlock>>,
    pub exit_code: i32,
    pub cwd: Arc<Dentry>,
    /// User id every permission check runs as (docs/kernel/perm.md §2).
    pub uid: u32,
    /// Group id every permission check runs as.
    pub gid: u32,
    /// Permission bits cleared from every file this process creates.
    pub umask: u16,
    pub fd_table: Vec<Option<FileDescriptor>>,
    /// Pending and blocked signals, the handler table and the stop flag.
    pub signals: SignalState,
    pub tasks: Vec<Option<Arc<TaskControlBlock>>>,
    pub task_res_allocator: RecycleAllocator,
    pub mutex_list: Vec<Option<Arc<dyn Mutex>>>,
    pub semaphore_list: Vec<Option<Arc<Semaphore>>>,
    pub condvar_list: Vec<Option<Arc<Condvar>>>,
    pub deadlock_detect_enabled: bool,
    pub mutex_detector: DeadlockDetector,
    pub semaphore_detector: DeadlockDetector,
}

/// Resource accounting used by the per-process deadlock detector.
pub struct DeadlockDetector {
    available: Vec<usize>,
    allocation: Vec<Vec<usize>>,
    need: Vec<Vec<usize>>,
}

impl DeadlockDetector {
    /// Creates an empty resource-accounting table.
    pub fn new() -> Self {
        Self {
            available: Vec::new(),
            allocation: Vec::new(),
            need: Vec::new(),
        }
    }

    /// Adds a resource type with the given initial availability.
    pub fn add_resource(&mut self, available: usize) {
        self.available.push(available);
        for row in self.allocation.iter_mut() {
            row.push(0);
        }
        for row in self.need.iter_mut() {
            row.push(0);
        }
    }

    /// Records a request and returns whether the resulting state is safe.
    pub fn request(
        &mut self,
        thread_count: usize,
        tid: usize,
        resource_id: usize,
        detect: bool,
    ) -> bool {
        self.ensure_threads(thread_count.max(tid + 1));
        self.need[tid][resource_id] += 1;
        if detect && !self.is_safe() {
            self.need[tid][resource_id] -= 1;
            false
        } else {
            true
        }
    }

    /// Moves one pending request into the allocation table.
    pub fn acquire(&mut self, tid: usize, resource_id: usize) {
        self.need[tid][resource_id] -= 1;
        self.allocate(tid, resource_id);
    }

    /// Records an acquisition which did not pass through a sync syscall.
    pub fn allocate(&mut self, tid: usize, resource_id: usize) {
        self.ensure_threads(tid + 1);
        self.available[resource_id] = self.available[resource_id].saturating_sub(1);
        self.allocation[tid][resource_id] += 1;
    }

    /// Records one released resource. A release without a matching acquisition
    /// is a user error, and changes nothing.
    pub fn release(&mut self, tid: usize, resource_id: usize) {
        if let Some(row) = self.allocation.get_mut(tid)
            && row[resource_id] > 0
        {
            row[resource_id] -= 1;
            self.available[resource_id] += 1;
        }
    }

    /// Returns whether every tracked thread can finish in some order.
    pub fn is_safe_for(&mut self, thread_count: usize) -> bool {
        self.ensure_threads(thread_count);
        self.is_safe()
    }

    fn ensure_threads(&mut self, thread_count: usize) {
        let resource_count = self.available.len();
        while self.allocation.len() < thread_count {
            self.allocation.push(vec![0; resource_count]);
            self.need.push(vec![0; resource_count]);
        }
    }

    fn is_safe(&self) -> bool {
        let mut work = self.available.clone();
        let mut finish = vec![false; self.need.len()];
        loop {
            let next = (0..self.need.len()).find(|&tid| {
                !finish[tid]
                    && self.need[tid]
                        .iter()
                        .zip(work.iter())
                        .all(|(need, available)| need <= available)
            });
            let Some(tid) = next else {
                break;
            };
            for (available, allocated) in work.iter_mut().zip(self.allocation[tid].iter()) {
                *available += allocated;
            }
            finish[tid] = true;
        }
        finish.into_iter().all(|finished| finished)
    }
}

impl ProcessControlBlockInner {
    #[allow(unused)]
    pub fn get_user_token(&self) -> usize {
        self.memory_set.token()
    }

    pub fn alloc_fd(&mut self) -> usize {
        if let Some(fd) = (0..self.fd_table.len()).find(|fd| self.fd_table[*fd].is_none()) {
            fd
        } else {
            self.fd_table.push(None);
            self.fd_table.len() - 1
        }
    }

    pub fn alloc_tid(&mut self) -> usize {
        self.task_res_allocator.alloc()
    }

    pub fn dealloc_tid(&mut self, tid: usize) {
        self.task_res_allocator.dealloc(tid)
    }

    pub fn thread_count(&self) -> usize {
        self.tasks.len()
    }

    pub fn get_task(&self, tid: usize) -> Arc<TaskControlBlock> {
        self.tasks[tid].as_ref().unwrap().clone()
    }
}

/// Write into the fresh user stack; the size check in `exec` guarantees it fits.
fn write_user(token: usize, va: usize, bytes: &[u8]) {
    copy_to_user(token, va as *mut u8, bytes).expect("argv fits in the user stack");
}

impl ProcessControlBlock {
    pub fn inner_exclusive_access(&self) -> RefMut<'_, ProcessControlBlockInner> {
        self.inner.exclusive_access()
    }

    /// The init process image is expected to be valid.
    pub fn new(elf_data: &[u8]) -> Arc<Self> {
        let process = Self::try_new(elf_data).expect("init process image is not a valid ELF");
        process.set_name("initproc");
        process
    }

    /// Build a process from a fresh image, or `None` when the image does not
    /// load; the caller decides whether that is fatal.
    pub fn try_new(elf_data: &[u8]) -> Option<Arc<Self>> {
        // memory_set with elf program headers/trampoline/trap context/user stack
        let (memory_set, ustack_base, entry_point) = MemorySet::from_elf(elf_data)?;
        // allocate a pid
        let pid_handle = pid_alloc();
        let process = Arc::new(Self {
            pid: pid_handle,
            inner: unsafe {
                UPSafeCell::new(ProcessControlBlockInner {
                    is_zombie: false,
                    name: [0; 16],
                    memory_set,
                    parent: None,
                    children: Vec::new(),
                    exit_code: 0,
                    cwd: root(),
                    uid: 0,
                    gid: 0,
                    umask: 0o022,
                    signals: SignalState::new(),
                    fd_table: vec![
                        // 0 -> the console, read-only
                        Some(FileDescriptor::new(
                            Arc::new(TtyFile::new(true, false)),
                            false,
                        )),
                        // 1 and 2 -> the console, write-only
                        Some(FileDescriptor::new(
                            Arc::new(TtyFile::new(false, true)),
                            false,
                        )),
                        Some(FileDescriptor::new(
                            Arc::new(TtyFile::new(false, true)),
                            false,
                        )),
                    ],
                    tasks: Vec::new(),
                    task_res_allocator: RecycleAllocator::new(),
                    mutex_list: Vec::new(),
                    semaphore_list: Vec::new(),
                    condvar_list: Vec::new(),
                    deadlock_detect_enabled: false,
                    mutex_detector: DeadlockDetector::new(),
                    semaphore_detector: DeadlockDetector::new(),
                })
            },
        });
        // create a main thread, we should allocate ustack and trap_cx here
        let task = Arc::new(TaskControlBlock::new(
            Arc::clone(&process),
            ustack_base,
            true,
        ));
        // prepare trap_cx of main thread
        let task_inner = task.inner_exclusive_access();
        let trap_cx = task_inner.get_trap_cx();
        let ustack_top = task_inner.res.as_ref().unwrap().ustack_top();
        let kstack_top = task.kstack.get_top();
        drop(task_inner);
        *trap_cx = TrapContext::app_init_context(
            entry_point,
            ustack_top,
            KERNEL_SPACE.exclusive_access().token(),
            kstack_top,
            linker_symbol_addr!(trap_handler),
        );
        // add main thread to the process
        let mut process_inner = process.inner_exclusive_access();
        process_inner.tasks.push(Some(Arc::clone(&task)));
        drop(process_inner);
        insert_into_pid2process(process.getpid(), Arc::clone(&process));
        // add main thread to scheduler
        add_task(task);
        Some(process)
    }

    /// Create a child process from a fresh image and link it under `self`; the
    /// caller keeps its own address space. `None` when the image does not load.
    pub fn spawn(self: &Arc<Self>, elf_data: &[u8]) -> Option<Arc<Self>> {
        let child = Self::try_new(elf_data)?;
        {
            let mut child_inner = child.inner_exclusive_access();
            child_inner.parent = Some(Arc::downgrade(self));
            let mut parent_inner = self.inner_exclusive_access();
            child_inner.uid = parent_inner.uid;
            child_inner.gid = parent_inner.gid;
            child_inner.umask = parent_inner.umask;
            parent_inner.children.push(Arc::clone(&child));
        }
        Some(child)
    }

    /// Only support processes with a single thread (checked by `sys_exec`).
    /// Returns false when the image cannot be loaded or `argv`/`envp` do not fit.
    pub fn exec(self: &Arc<Self>, elf_data: &[u8], args: Vec<String>, envs: Vec<String>) -> bool {
        let Some((memory_set, ustack_base, entry_point)) = MemorySet::from_elf(elf_data) else {
            return false;
        };
        let slot_size = core::mem::size_of::<usize>();
        let pointers = (args.len() + envs.len() + 2) * slot_size;
        let bytes: usize = args.iter().map(|arg| arg.len() + 1).sum::<usize>()
            + envs.iter().map(|env| env.len() + 1).sum::<usize>();
        if pointers + bytes + slot_size > USER_STACK_SIZE {
            return false;
        }
        let new_token = memory_set.token();
        // substitute memory_set
        self.inner_exclusive_access().memory_set = memory_set;
        // then we alloc user resource for main thread again
        // since memory_set has been changed
        let task = self.inner_exclusive_access().get_task(0);
        let mut task_inner = task.inner_exclusive_access();
        task_inner.res.as_mut().unwrap().ustack_base = ustack_base;
        task_inner.res.as_mut().unwrap().alloc_user_res();
        task_inner.trap_cx_ppn = task_inner.res.as_mut().unwrap().trap_cx_ppn();
        // push the argv and envp pointer arrays first, then their strings
        let mut user_sp = task_inner.res.as_mut().unwrap().ustack_top() - pointers;
        let argv_base = user_sp;
        let envp_base = argv_base + (args.len() + 1) * slot_size;
        for (i, arg) in args.iter().enumerate() {
            user_sp -= arg.len() + 1;
            write_user(new_token, argv_base + i * slot_size, &user_sp.to_ne_bytes());
            write_user(new_token, user_sp, arg.as_bytes());
            write_user(new_token, user_sp + arg.len(), &[0]);
        }
        for (i, env) in envs.iter().enumerate() {
            user_sp -= env.len() + 1;
            write_user(new_token, envp_base + i * slot_size, &user_sp.to_ne_bytes());
            write_user(new_token, user_sp, env.as_bytes());
            write_user(new_token, user_sp + env.len(), &[0]);
        }
        write_user(
            new_token,
            argv_base + args.len() * slot_size,
            &0usize.to_ne_bytes(),
        );
        write_user(
            new_token,
            envp_base + envs.len() * slot_size,
            &0usize.to_ne_bytes(),
        );
        // make the user_sp aligned to 8B for k210 platform
        user_sp -= user_sp % slot_size;
        // initialize trap_cx
        let mut trap_cx = TrapContext::app_init_context(
            entry_point,
            user_sp,
            KERNEL_SPACE.exclusive_access().token(),
            task.kstack.get_top(),
            linker_symbol_addr!(trap_handler),
        );
        trap_cx.x[10] = args.len();
        trap_cx.x[11] = argv_base;
        trap_cx.x[12] = envp_base;
        *task_inner.get_trap_cx() = trap_cx;
        drop(task_inner);
        // The new image is installed, so this exec succeeds: close CLOEXEC fds.
        let mut inner = self.inner_exclusive_access();
        // Handler addresses belong to the replaced image (docs/kernel/signal.md §3).
        inner.signals.reset_for_exec();
        for fd in inner.fd_table.iter_mut() {
            if fd.as_ref().is_some_and(|descriptor| descriptor.cloexec) {
                *fd = None;
            }
        }
        true
    }

    /// Only support processes with a single thread.
    pub fn fork(self: &Arc<Self>) -> Arc<Self> {
        let mut parent = self.inner_exclusive_access();
        assert_eq!(parent.thread_count(), 1);
        // clone parent's memory_set completely including trampoline/ustacks/trap_cxs
        let memory_set = MemorySet::from_existed_user(&parent.memory_set);
        // alloc a pid
        let pid = pid_alloc();
        // create child process pcb
        let child = Arc::new(Self {
            pid,
            inner: unsafe {
                UPSafeCell::new(ProcessControlBlockInner {
                    is_zombie: false,
                    name: parent.name,
                    memory_set,
                    parent: Some(Arc::downgrade(self)),
                    children: Vec::new(),
                    exit_code: 0,
                    cwd: Arc::clone(&parent.cwd),
                    uid: parent.uid,
                    gid: parent.gid,
                    umask: parent.umask,
                    fd_table: parent.fd_table.clone(),
                    signals: parent.signals.fork_from(),
                    tasks: Vec::new(),
                    task_res_allocator: RecycleAllocator::new(),
                    mutex_list: Vec::new(),
                    semaphore_list: Vec::new(),
                    condvar_list: Vec::new(),
                    deadlock_detect_enabled: false,
                    mutex_detector: DeadlockDetector::new(),
                    semaphore_detector: DeadlockDetector::new(),
                })
            },
        });
        // add child
        parent.children.push(Arc::clone(&child));
        // create main thread of child process
        let task = Arc::new(TaskControlBlock::new(
            Arc::clone(&child),
            parent
                .get_task(0)
                .inner_exclusive_access()
                .res
                .as_ref()
                .unwrap()
                .ustack_base(),
            // here we do not allocate trap_cx or ustack again
            // but mention that we allocate a new kstack here
            false,
        ));
        // attach task to child process
        let mut child_inner = child.inner_exclusive_access();
        child_inner.tasks.push(Some(Arc::clone(&task)));
        drop(child_inner);
        // modify kstack_top in trap_cx of this thread
        let task_inner = task.inner_exclusive_access();
        let trap_cx = task_inner.get_trap_cx();
        trap_cx.kernel_sp = task.kstack.get_top();
        drop(task_inner);
        insert_into_pid2process(child.getpid(), Arc::clone(&child));
        // add this thread to scheduler
        add_task(task);
        child
    }

    pub fn getpid(&self) -> usize {
        self.pid.0
    }

    /// Name this process after the program it runs (docs/kernel/userland.md §3).
    pub fn set_name(&self, path: &str) {
        let base = path.rsplit('/').next().unwrap_or(path);
        let mut name = [0u8; 16];
        let len = base.len().min(15);
        name[..len].copy_from_slice(&base.as_bytes()[..len]);
        self.inner_exclusive_access().name = name;
    }

    /// This process's row of the process table (docs/kernel/userland.md §2).
    pub fn procinfo(&self) -> ProcInfo {
        let inner = self.inner_exclusive_access();
        // The zombie and stopped conditions are process-wide, so they win over
        // the main thread's scheduling state.
        let state = if inner.is_zombie {
            b'Z'
        } else if inner.signals.stopped {
            b'T'
        } else {
            let task = inner.tasks.first().and_then(|task| task.as_ref());
            let status = task.map(|task| task.inner_exclusive_access().task_status);
            match status {
                Some(TaskStatus::Blocked) => b'S',
                _ => b'R',
            }
        };
        let ppid = inner
            .parent
            .as_ref()
            .and_then(|parent| parent.upgrade())
            .map_or(0, |parent| parent.getpid());
        ProcInfo {
            pid: self.pid.0 as u32,
            ppid: ppid as u32,
            state: state as u32,
            name: inner.name,
        }
    }
}
