# linur — the device layer and the console tty (M3.1)

Status: interface contract for M3.1. Read with `spec/02` (M3.1), `spec/01` §3,
`spec/03` §6, `docs/kernel/vfs.md` §7/§13, `docs/kernel/perm.md` §3/§5/§6/§9,
`docs/kernel/errno.md` §6, `docs/kernel/syscall.md` §2/§3 and
`docs/kernel/hal.md` §4.

M3.1 gives the kernel a device table and the console it opens: the NS16550A UART
in `os/src/drivers/uart.rs`, one tty with a canonical line discipline in
`os/src/drivers/tty.rs`, and major/minor dispatch in `os/src/drivers/dev.rs`.
`open` of a device node reaches a driver here for the first time, and
descriptors 0, 1 and 2 become the console tty. `Stdin` and `Stdout`
disappear.

Input stays polled in the read path. The timer is still the only interrupt
source, no interrupt handler takes a kernel lock, and the premise recorded in
`docs/kernel/block.md` §6 stands.

## 1. Scope

In: device numbers and the dispatch table; the NS16550A driver (init, polled
receive, transmit); one tty with a 1024-byte canonical buffer; the line
discipline (ICANON, ECHO, ISIG); the console file object; `open` dispatch for
`S_IFCHR`; descriptors 0, 1 and 2; `EINTR`; the tests.

Out: interrupt-driven input and a wait queue (M3.2, where `^C` must interrupt a
program that is not inside a read); `termios`, `ioctl`, `OPOST`/`ONLCR`,
`IXON` flow control and raw mode (M6.1); a second tty and the `/dev/ttyS0`
node (M3.4/M6.1); the VGA console as a backend (M3.4); sessions, process groups
and the controlling tty, which give ISIG its final target (M3.5); `/dev/null`,
`/dev/zero`, `/dev/port` and the memory devices (M6.2); the x86_64 console
(M5.4).

The kernel's own `println!` keeps using `hal::Console` over SBI
(`os/src/console.rs`); only user I/O goes through the tty. `sbi-rt` leaves in
M5.5, and the kernel log moves to the UART driver then.

## 2. Device numbers and the table

Device numbers keep the encoding and the numbering the M2.3 nodes already use
(`docs/kernel/perm.md` §3/§9): `dev = (major << 8) | minor`, stored in the
inode's `direct[0]`.

| major | minor | node | M3.1 |
|---|---|---|---|
| 5 | 1 | `/dev/console` | answered: the console tty |
| 1 | 3 | `/dev/null` | `ENXIO`, M6.2 |
| 1 | 5 | `/dev/zero` | `ENXIO`, M6.2 |
| 4 | 64 | `/dev/ttyS0` | no node yet; M3.4/M6.1 gives the second tty its node |

`os/src/drivers/dev.rs` owns the dispatch:

```rust
/// Open the device `dev`; `None` means no driver backs it, which open reports as ENXIO.
pub fn open(dev: u32, readable: bool, writable: bool) -> Option<Arc<dyn File>>;
```

It is a `match` on `dev`, not the 0.11 two-dimensional `[major][minor]` array:
one entry fills a 256-major array with `None` and turns the next device into a
special case of a data structure that carries nothing.

`vfs::open` (`docs/kernel/vfs.md` §7) keeps its order: flags are validated,
the directory branch is unchanged, and for a non-directory the permission check
runs before the type dispatch. It then branches:

* regular file: `Arc<OSInode>`, as before, `O_TRUNC` included;
* character or block device: `dev::open(inode.dev(), readable, writable)`, and
  `None` is `ENXIO`;
* FIFO: `dev()` is 0, so no driver answers and the call is `ENXIO` until M6.2;
* `O_DIRECTORY` on a device node stays `ENOTDIR`, decided before the
  dispatch; `O_TRUNC` on a device node is ignored, as it is for a character
  device on Linux.

The return type becomes `Result<Arc<dyn File>, isize>`. `OSInode` stays the
regular-file object, and `sys_open` still stores one `FileDescriptor` per
call.

## 3. The UART

The board is QEMU `virt`: an NS16550A at `0x1000_0000`. `os/src/boards/qemu.rs`
adds `(0x1000_0000, 0x100)` to `MMIO`, which `MemorySet` maps identity, read
and write, like every other board window; it also adds
`pub const UART0: usize`.

| offset | register | use |
|---|---|---|
| 0 | RBR/THR | receive byte / transmit byte |
| 1 | IER | 0: no interrupt |
| 2 | FCR | 0x07: FIFOs on and cleared |
| 3 | LCR | 0x80 selects the divisor latch; 0x03 is 8N1 |
| 5 | LSR | bit 0: a byte waits; bit 5: the transmitter is empty |

`os/src/drivers/uart.rs`:

```rust
/// Bring the UART up: 115200 8N1, FIFOs on, interrupts off.
pub fn init();

/// Write one byte, waiting for the transmitter to be empty.
pub fn put_byte(byte: u8);

/// The byte waiting in the receive register, if any.
pub fn poll_byte() -> Option<u8>;
```

`init` writes IER 0, LCR 0x80, DLL 1 and DLM 0 (divisor 1 for 115200 at
1.8432 MHz), LCR 0x03 and FCR 0x07. It runs once from `rust_main` after
`mm::init`, before the init process exists. QEMU ignores the divisor; a real
16550 needs it.

Receive is polled: LSR bit 0 set means RBR holds a byte. No interrupt is
programmed, IER stays 0 and `os/src/trap/` is untouched. `x86-boot` keeps its
own output-only 16550, and `hal` gains no device trait.

## 4. The tty

One tty exists. `os/src/drivers/tty.rs`:

```rust
/// The console tty: the line being edited and whether it is complete.
struct Tty {
    buf: [u8; LINE_MAX],
    len: usize,
    ready: bool,
}
```

`LINE_MAX` is 1024, the queue size 0.11's line discipline uses. The tty lives
in one `lazy_static` `UPSafeCell`; only syscall context touches it in M3.1, so
the lock needs no interrupt discipline. A byte that arrives when the line is
full is dropped without an echo, as `copy_to_cooked` drops it when the queue is
full.

The console file drives both directions:

* `read` loops. With a complete line it takes `min(n, len)` bytes and returns
  the count; the rest of the line stays for the next call, so a one-byte read
  like the shell's `getchar` drains a line one byte at a time. With no complete
  line it polls the UART, feeds the line discipline with one byte, or calls
  `suspend_current_and_run_next` when no byte waits. `n == 0` returns 0.
* `write` sends every byte of the user buffer through `uart::put_byte` and
  returns the buffer length. There is no write queue: the UART's transmitter is
  the queue, and M3.1 has no interrupt that would drain one.

The waiting task stays `Ready` and is charged a stride per spin, the wait the
old `Stdin` used. A wait queue appears in M3.2 with the first interrupt-driven
producer.

## 5. The line discipline

| input | action | echo |
|---|---|---|
| LF `0x0A`, CR `0x0D` | append LF, mark the line ready | `"\r\n"` |
| ERASE `0x7F` | drop the last byte, if any | `"\b \b"` |
| KILL `0x15` | discard the line | `"\r\n"` |
| EOF `0x04` | with bytes: mark the line ready, no LF; without bytes: mark the empty line ready | none |
| INTR `0x03` | discard the line, raise `SIGINT` on the current process, `read` returns `-EINTR` | none |
| QUIT `0x1c` | discard the line, raise `SIGQUIT`, `read` returns `-EINTR` | none |
| QUIT `0x1C`, SUSP `0x1A` | ignored | none |
| anything else | store it if the line has room | the byte |

* CR is stored as LF (ICRNL). An input that sends CR and LF for one line ends
  two lines; the tests terminate every line with one byte.
* Echo goes to the same UART, byte for byte. A line end echoes `"\r\n"`;
  output has no `OPOST`/`ONLCR`, so `write` bytes leave unchanged and a
  program's `"\n"` reaches the terminal without a CR. 0.11 translates in
  `OPOST`; the difference is recorded for M6.1 with `termios`.
* `^C` and `^\` target the process inside `read`, the only process the tty can
  name before process groups exist (M3.5). Since M3.2 delivery runs on the way
  back to user mode (`docs/kernel/signal.md` §5): a program with a handler sees
  `EINTR` and its handler runs; without one it dies with `SIGINT`, which is
  `exit(2)`.
* `^Z` does nothing, as in 0.11 (M3.5 names the target).
* Bytes above `0x7F` are stored and echoed unchanged; there is no UTF-8 or
  character-set state.

## 6. The console file

`os/src/drivers/tty.rs` also holds the file object:

```rust
/// The console tty as an open file.
pub struct TtyFile {
    readable: bool,
    writable: bool,
}
```

`File` for it: `read` and `write` as in §4, `stat` as below, and the default
`lseek` (`ESPIPE`) and `getdents` (`ENOTDIR`). `dev::open` builds it from
the open flags.

| field | value |
|---|---|
| `st_dev` | 1 |
| `st_mode` | `S_IFCHR \| 0o666` |
| `st_uid`, `st_gid` | 0 |
| `st_rdev` | `makedev(5, 1)` |
| `st_nlink` | 1 |
| `st_blksize` | 512 |

The values are the device's, not a copy of the inode's live metadata:
`chmod("/dev/console")` changes the inode and the next `open` reports it, and
a descriptor that is already open keeps the table above.

`ProcessControlBlock::new` installs the console on descriptors 0, 1 and 2:
0 readable only, 1 and 2 writable only. A `read` of descriptor 1 is now
`EBADF` from `sys_read`, not the old `panic!` in `Stdout::read`.

## 7. Errors

* `ENXIO` (`-6`): `open` of a special file no driver answers —
  `/dev/null`, `/dev/zero`, the memory devices (M6.2) and every FIFO node
  (M6.2). The permission check runs first, so a caller that may not open the node
  still gets `EACCES`.
* `EINTR` (`-4`): `read` returned after ISIG saw `^C` or `^\`. A program with a
  handler for that signal sees the value and keeps running
  (`docs/kernel/signal.md` §8); without one the default action terminates it.
* `read` returns 0 at end of file: an empty `^D` line. The next `read`
  blocks again; EOF is not sticky.
* `EINVAL` for an invalid flag combination and `EACCES` for the permission
  predicate are unchanged and decided before the device dispatch.

## 8. Tests

`user/src/bin/tty_test.rs` boots alone (`make -C os test TEST=tty_test`)
because it needs input. `usertests.rs` lists it in the exclusion comment, so
the suite stays at 77 cases. It prints `tty_test: X/Y passed` and exits 0 only
when every case held, the shape `dev_test` uses.

| case | feed | expected |
|---|---|---|
| canonical line | `hello\n` | `read` 6, `hello\n` |
| ICRNL | `crlf\r` | `read` 5, `crlf\n` |
| ERASE | `ab 0x7F c\n` | `read` 3, `ac\n` |
| KILL | `junk 0x15 ok\n` | `read` 3, `ok\n` |
| half line at `^D` | `tail 0x04` | `read` 4, `tail` |
| empty line at `^D` | `0x04` | `read` 0 |
| `^C` while blocked | `0x03` | the process dies with `SIGINT` (`exit(2)`) |

The harness feeds the whole file in one go after a delay. QEMU's serial backend
holds the bytes until the UART receive FIFO has room, so the 31-byte burst
survives the 16-byte FIFO (measured, `notes/m31.md`). `os/Makefile` gains
`STDIN ?= /dev/null` and `STDIN_DELAY ?= 2`; the test target feeds
`(sleep $(STDIN_DELAY); cat $(STDIN))` into QEMU's stdin through process
substitution, so the pipeline keeps one stage and `pipefail` keeps the raw QEMU
status. `make run` is unchanged.

`scripts/verify.sh` gains one phase next to the lone-sleeper boot:
`TEST=tty_test`, `STDIN_DELAY=6`, `TEST_TIMEOUT=60`, and the input above written
by one `printf`. The phase asserts: QEMU status 1 (the `^C`
death of pid 0 collapses to 1), `tty_test: 6/6 passed`, both `^C` markers
`[kernel] killed by signal 2` and
`[kernel] Idle process exit with exit_code 2`, and two echo markers. An echoed
line end is a CR and no program output produces one, so `hello\r` and
`junk\r` in the log prove ECHO. A failure fails the suite verdict;
`--negative` skips the phase like the x86 and lone-sleeper phases.

`verify/report.json` gains a `tty` object beside `solo_sleep` — `app`,
`boot.exit_code` 1, `boot.expected` 1, `marker`, `echo`, `sigint` — and
`schema` becomes 2. M3.2 adds a `signals` object beside it (`app`, `boot`,
`marker`) for the `sigint_test` boot.

## 9. Deliberately not in M3.1

Interrupt-driven receive, type-ahead, and `^C` interrupting a program that is
not reading: still open, and it needs the PLIC, a kernel-mode trap path and a
wait queue. `^Z`: M3.5. `termios`, `ioctl`,
`OPOST`/`ONLCR`, `IXON` and raw mode: M6.1. A second tty and
`/dev/ttyS0`: M3.4/M6.1. The VGA console as a backend: M3.4. Process groups,
sessions and the controlling tty, the final target of ISIG: M3.5. `/dev/null`,
`/dev/zero`, `/dev/port` and the memory devices: M6.2. The x86_64 console and
its own UART: M5.4.
