# linur — documentation

Where a document lives and what to read it for. Each file names the milestone
contract it was written for and is kept current afterwards: read it as the
description of the code as it stands. Section numbers are part of the address —
code comments cite `docs/kernel/<file>.md §N`, and renumbering a section means
updating those citations in the same commit (`writing.md`).

| path | kind | covers | read it when |
|---|---|---|---|
| `spec/01-rCore-vs-linux011.md` (+ `.zh.md`) | contract | the measured gap to Linux 0.11, subsystem by subsystem, and the recovered lab commits | planning a milestone, or doubting a parity claim |
| `spec/02-roadmap.md` (+ `.zh.md`) | contract | M1–M6 with deliverables and acceptance | starting or resuming a milestone |
| `spec/03-parity-checklist.md` (+ `.zh.md`) | contract | the v1.0 acceptance checklist | before calling a milestone done |
| `kernel/alloc.md` | reference | the C heap ABI, the frame map, the `alloc/` submodule | changing heap or frame allocation |
| `kernel/block.md` | reference | virtio-blk, the request queue, the buffer cache | changing I/O or caching |
| `kernel/vfs.md` | reference | VFS objects, the path walk, the fd table, open semantics | changing the filesystem interface |
| `kernel/perm.md` | reference | credentials, the permission predicate, mounts, `/dev`, `struct stat` | changing permission checks or metadata |
| `kernel/tty.md` | reference | the device table, the NS16550A UART, the console tty and its line discipline | changing a device node or console input/output |
| `kernel/signal.md` | reference | signal numbers, the pending/blocked words, delivery, the handler frame, `SIGKILL`/`SIGSTOP` | changing signal delivery or a handler |
| `kernel/elf.md` | reference | the ELF loader, `envp`, `#!` scripts | changing `exec` |
| `kernel/fs.md` | reference | the `fs/` submodule and `linur-io/fs` | touching the filesystem crate |
| `kernel/hal.md` | reference | the `hal` traits | adding a platform capability |
| `kernel/errno.md` | reference | the errno values and the fault-safe copy layer | returning an error from a syscall |
| `kernel/syscall.md` | reference | syscall numbers, the calling convention, per-call error sets | adding or changing a syscall |
| `kernel/userland.md` | reference | the libc, `sh`, the coreutils, the image layout, the init process | changing a user program, the shell or the image |
| `kernel/x86-boot.md` | reference | loader, long mode, serial output, exit | touching `x86-boot/` |
| `guides/debugging.md` | guide | the serial log, panic traces, the QEMU monitor, gdb | something is broken |
| `writing.md` | policy | how docs, comments and commits are written | writing any of them |

`spec/00-requirements.md` and `spec/99-lineage.md` are the owner's private
records: untracked, and not part of this index.

## Where a new document goes

* A new subsystem starts its own file: `docs/kernel/<subsystem>.md`, named after
  the subsystem, not after the milestone that introduced it.
* A new milestone on a subsystem that already has a file goes into that file.
* An operator procedure — build, boot, debug, hardware bring-up — goes under
  `docs/guides/`.
* A contract that v1.0 acceptance depends on goes into `docs/spec/`, in English
  with a `.zh.md` translation beside it.
* Only tracked material lives under `docs/`. Private notes stay in `notes/`,
  which is not tracked.
