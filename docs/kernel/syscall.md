# linur — syscall numbers and the calling convention

Status: the single table for syscall numbers, arguments and per-call error sets.
The errno values are in `docs/kernel/errno.md` §6; the semantics of each call are
in the subsystem document named in §3. A number is added here and in
`os/src/syscall/table.rs` in the same commit.

## 1. Numbering and convention

* Numbers are Linux riscv64 numbers where the call exists there; a call linur
  adds takes the 1000+ extension family (`spec/01` §4). The thread and
  synchronisation set is 1000–1032; M2.1 continues at 1040, M3.2 uses 1044–1046
  for `sigaction`/`sgetmask`/`ssetmask`, M3.3 uses 1047 for `getprocinfo`, and
  1048 is `sigreturn`. 1049 is the next free extension number.
* `creat` has no number: it is the libc wrapper over `open`, as on Linux.
* `dup2` takes an extension number because riscv64 Linux keeps only `dup3`.
* The `dirfd`/`AT_FDCWD` argument of the Linux calls these numbers belong to is
  implicit: `path` is resolved against the process cwd, exactly like `chdir`.
* Up to six arguments: `a0`–`a5` (`x10`–`x15`), number in `a7` (`x17`), result
  in `a0`. A call returns a non-negative result on success and `-errno` on
  failure.
* The number→handler table is per architecture: `os/src/syscall/table.rs` holds
  the riscv64 table, x86_64 numbers differ and arrive with the M5.4 port, and the
  handlers behind the table are the shared semantic core.

## 2. The table

| number | call | arguments | success | errors |
|---|---|---|---|---|
| 17 | `getcwd` | `buf`, `size` | bytes written including the NUL | `ERANGE`, `EFAULT` |
| 33 | `mknod` | `path`, `mode`, `dev` | 0 | `EEXIST`, `ENOENT`, `ENOTDIR`, `EINVAL`, `EPERM`, `EACCES`, `ENAMETOOLONG`, `EFAULT` |
| 34 | `mkdir` | `path`, `mode` | 0 | `EEXIST`, `ENOENT`, `ENOTDIR`, `ENAMETOOLONG`, `EFAULT` |
| 35 | `unlink` | `path`, `flags` | 0 | `ENOENT`, `ENOTDIR`, `EISDIR`, `ENOTEMPTY`, `EINVAL`, `EFAULT` |
| 37 | `link` | `oldpath`, `newpath` | 0 | `ENOENT`, `EEXIST`, `ENOTDIR`, `EISDIR`, `ENAMETOOLONG`, `EFAULT` |
| 38 | `rename` | `oldpath`, `newpath` | 0 | `ENOENT`, `EEXIST`, `ENOTDIR`, `EISDIR`, `ENOTEMPTY`, `EINVAL`, `EFAULT` |
| 48 | `access` | `path`, `mode` | 0 | `EACCES`, `EINVAL`, `ENAMETOOLONG`, `EFAULT` |
| 49 | `chdir` | `path` | 0 | `ENOENT`, `ENOTDIR`, `ENAMETOOLONG`, `EFAULT` |
| 53 | `chmod` | `path`, `mode` | 0 | `ENOENT`, `ENOTDIR`, `EPERM`, `ENAMETOOLONG`, `EFAULT` |
| 54 | `chown` | `path`, `uid`, `gid` | 0 | `ENOENT`, `ENOTDIR`, `EPERM`, `ENAMETOOLONG`, `EFAULT` |
| 56 | `open` | `path`, `flags`, `mode` | fd | `ENOENT`, `EEXIST`, `ENOTDIR`, `EISDIR`, `EINVAL`, `ENAMETOOLONG`, `ENXIO`, `EFAULT` |
| 61 | `getdents64` | `fd`, `buf`, `len` | bytes written | `EBADF`, `ENOTDIR`, `EFAULT` |
| 62 | `lseek` | `fd`, `offset`, `whence` | new offset | `EBADF`, `ESPIPE`, `EINVAL` |
| 79 | `stat` | `path`, `buf` | 0 | `ENOENT`, `ENOTDIR`, `ENAMETOOLONG`, `EFAULT` |
| 80 | `fstat` | `fd`, `buf` | 0 | `EBADF`, `EFAULT` |
| 166 | `umask` | `mask` | the previous mask | — |
| 214 | `brk` | `addr` | the new break | `ENOMEM` |
| 215 | `munmap` | `start`, `len` | 0 | `EINVAL` |
| 222 | `mmap` | `start`, `len`, `prot` | 0 | `EINVAL` |
| 1040 | `spawn` | `path` | the child pid | `ENOENT`, `ENAMETOOLONG`, `ENOEXEC` |
| 1041 | `trace` | `request`, `id`, `data` | request-dependent (`docs/kernel/syscalls.md` §6) | `EINVAL`, `EFAULT` |
| 1042 | `set_priority` | `priority` | the priority | `EINVAL` |
| 1043 | `dup2` | `oldfd`, `newfd` | the new descriptor | `EBADF` |
| 129 | `kill` | `pid`, `signum` | 0 | `ESRCH`, `EINVAL` |
| 1044 | `sigaction` | `signum`, `act`, `oldact` | 0 | `EINVAL`, `EFAULT` |
| 1045 | `sgetmask` | — | the blocked word | — |
| 1046 | `ssetmask` | `mask` | the previous blocked word | — |
| 1047 | `getprocinfo` | `buf`, `max` | the number of records written | `EFAULT` |
| 1048 | `sigreturn` | — | interrupted `a0` | `SIGSEGV` on invalid frame |

`unlinkat`'s flags are `AT_REMOVEDIR` = 0x200 (Linux); `rmdir(path)` is
`unlink(path, AT_REMOVEDIR)` at the libc layer. `open`'s `mode` is the permission
bits a file created with `O_CREAT` gets, masked by umask (M2.3).

Since M2.3 every path-taking call in the table can also return `EACCES`. Since
M3.1 `open` of a character device answers through the device table
(`docs/kernel/tty.md` §2) and returns `ENXIO` only when no driver backs the node.

## 3. Where the semantics live

| calls | document |
|---|---|
| `getcwd`, `mkdir`, `unlink`, `link`, `rename`, `chdir`, `open`, `getdents64`, `lseek`, `stat`, `fstat` | `docs/kernel/vfs.md` §4–§11 |
| `mknod`, `access`, `chmod`, `chown`, `umask` | `docs/kernel/perm.md` §6–§7 |
| `brk`, `munmap`, `mmap`, `dup2`, `spawn`, `trace`, `set_priority` | `docs/kernel/syscalls.md` §3–§9 |
| `kill`, `sigaction`, `sgetmask`, `ssetmask`, `sigreturn` | `docs/kernel/signal.md` §4/§6 |
| `getprocinfo` | `docs/kernel/userland.md` §2 |

The console's `read` and `write` are specified in `docs/kernel/tty.md` §4 and §7.

`exec` and `spawn` resolve their path through the same cwd-relative walker as the
calls above; `envp`, `#!` scripts and the loader are specified in
`docs/kernel/elf.md` §4/§5.
