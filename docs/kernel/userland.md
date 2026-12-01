# linur — the userland: libc, shell and coreutils (M3.3)

Status: interface contract for M3.3. Read with `spec/02` (M3.3), `spec/01` §4,
`docs/kernel/syscall.md` (the numbers and the calling convention),
`docs/kernel/elf.md` §4/§5 (argv, envp, `#!`), `docs/kernel/tty.md` (the console,
`^C` and `EINTR`) and `docs/kernel/signal.md` §5 (delivery).

M3.3 turns the 55 test programs into a system someone can use: an image with a
`/bin` directory, a shell that runs commands from the console or from a script,
coreutils, and one extension call that lets `ps` read the process table. Test
programs remain in `usertests` and are packaged in test images.

## 1. Scope

In: the process-info call (1047) and the process name; the image layout
(`/bin`, `/etc`, `/dev`); the `user_lib` additions the shell and the coreutils
need; `sh` with redirection, pipes, `;`, `cd`, `exit` and script mode; `ls`,
`cat`, `mkdir`, `rm`, `ln`, `ps`, `echo`, `pwd`, `rmdir`, `mv`, `cp`; `/etc/rc`; the init process;
the tests.

Out: job control, process groups and the controlling tty (M3.5) — so `^C`
cannot interrupt a program the shell is waiting for; `termios`, `ioctl` and raw
mode (M6.1); a second tty (M3.4/M6.1); `/dev/null` and the memory devices
(M6.2); `mount`, `chroot`, `setuid` and the rest of the 0.11 set (M6.1); C
programs and a C ABI on the libc; a PATH variable, globbing, quoting, variables,
history, line editing and `&&`/`||`; `ls` options; `cp` and `mv`.

## 2. The process-info call

`getprocinfo(buf, max)` is 1047, the next number in the documented 1000+
extension family (`docs/kernel/syscall.md` §1). v1.0 has no `/proc`, and 0.11
offers no interface a `ps` could use, so the call is the interface.

```rust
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
```

`buf` is a user array of `max` `ProcInfo` records, 28 bytes each. The call fills
the table in pid order, at most `max` records, and returns the number written.
The whole table is filled in one call: the caller does not scan pids, and `ps`
does not need a termination convention beyond the return value.

* `max == 0`: nothing is written, 0 is returned, and `buf` may be null.
* `buf` is translated and checked before anything is written, so a bad address
  is `EFAULT` and changes nothing.
* The table is a snapshot of the moment the call runs; a process that exits
  during the copy keeps its row.

### States

`TaskStatus` is per thread, and the zombie and stopped conditions live on the
process, so the letter is composed from three places. The main thread (tid 0)
supplies the thread state, and the process-level conditions win:

| condition | letter |
|---|---|
| `is_zombie` | `Z` |
| `signals.stopped` | `T` |
| main thread `Running` or `Ready` | `R` |
| main thread `Blocked` | `S` |

`ppid` is the pid of the parent process; the init process has no parent and
reports 0.

## 3. The process name

`ProcessControlBlock` gains a `name: [u8; 16]`. `exec` sets it to the basename
of the path it loaded, truncated to 15 bytes and NUL-padded, so a process is
named after the program it is running. `fork` copies the parent's name, and
`spawn` names the child after its path. The init process is named `initproc`,
set where it is built.

A name is not a path: `/bin/ls` and `ls` both name the process `ls`.

## 4. The image layout

```
/            initproc
/bin         sh, ls, cat, mkdir, rm, rmdir, cp, mv, ln, ps, echo, pwd
/etc         rc
/dev         console (5,1), null (1,3), zero (1,5)
/tmp         created at boot by /etc/rc
```

A build with `TEST` set also includes the test programs in the root directory.
`TEST=1` boots `usertests`, and `TEST=<name>` boots the named program. The
normal image omits test programs.

`easy-fs-fuse` packs the stage directory's regular files into the root and, for
each of the two directory names it knows (`bin`, `etc`), packs that directory's
regular files into a directory of the same name. A deeper directory or an
unknown one is skipped, as before. The stage directory is
`user/build/stage/`, with `bin/` and `etc/` inside it; `user/Makefile` puts the
`/bin` programs there and copies `user/etc/rc` to `stage/etc/rc`.

`/dev` is not staged: the packer creates the three device nodes it has always
created (`docs/kernel/perm.md` §9).

`/etc/rc` is a tracked file in the repository, not a string in a build script:

```sh
#!/bin/sh
# boot script
echo rc: boot
mkdir /tmp
cd /tmp
ls
```

It is a `#!` script, so the kernel's shebang handling
(`docs/kernel/elf.md` §5) makes its argv `[/bin/sh, /etc/rc]` when it is exec'd
directly. The init process passes the same argv explicitly (§8).

## 5. The libc

`user/src/lib.rs` stays a Rust crate; M3.3 adds no C ABI, because nothing links
against it yet (`spec/02` §5). The additions:

* `getprocinfo(buf: &mut [ProcInfo]) -> isize` and the `ProcInfo` struct.
* `console::printf(fd, args)` and a `write!`-style `Write` implementation over
  an arbitrary descriptor, so a coreutil can print to a redirected fd without
  owning the process's stdout. `print!`/`println!` keep writing to fd 1.
* `console::read_byte() -> Input` and `console::getchar() -> Option<u8>`:
  `read_byte` distinguishes `EINTR` (`^C`) from EOF (`^D`) so the shell can
  discard the current line and re-prompt; `getchar` retries on `EINTR` and
  returns `None` at EOF.
* `parse::atoi(s) -> i32` for `exit <n>`.

Everything else the shell and the coreutils need already exists: `open`,
`close`, `dup`, `dup2`, `read`, `write`, `getdents`, `stat`, `mkdir`, `unlink`,
`link`, `chdir`, `getcwd`, `fork`, `exec`, `waitpid`, `exit`, `signal`.

## 6. `sh`

`user/src/sh.rs` is the shell. Two invocations:

* `sh` reads the console.
* `sh <path>` reads the script at `path`: the whole file is read into memory
  and executed line by line, and the child processes keep the console on
  descriptors 0, 1 and 2. A script's commands therefore read the console, not
  the script file. This is a recorded divergence from a POSIX shell, whose
  stdin for a script's commands is the script itself; it is what makes `cat`
  with no arguments behave the same in a script as at the console.

### Syntax

1. A line is split on `;` into commands, left to right. A line whose first
   non-space byte is `#` is a comment; an empty line is skipped.
2. Each command is split on `|` into a pipeline. Each child connects its
   input and output and closes the original pipe descriptors before `exec`.
   The shell waits for every stage before reading the next command.
3. Within a stage, the tokens `<` and `>` take the following token as a path;
   every other token is an argument, and the first is the command. There is no
   quoting, so an argument cannot contain a space.
4. `>` truncates and creates; there is no `>>`.

### Builtins

| builtin | behaviour |
|---|---|
| `cd [path]` | `chdir`; with no argument it goes to `/`. The shell's cwd changes; no child is created |
| `exit [n]` | leave with status `n` (default 0) |

`cd` is a builtin because a child cannot change its parent's cwd. The shell
keeps no cwd string: the kernel's cwd is the only copy, and every child inherits
it at `fork`.

### Command lookup

The first token is tried as `/bin/<name>`; if that fails with `ENOENT` the
token is tried as it stands, so `hello_world` in the root directory runs and
`/bin/ls` also works. There is no `PATH` variable.

### Errors

Three fixed messages, written to fd 2:

| condition | message |
|---|---|
| the lookup found no file | `sh: <name>: no such file` |
| `exec` failed for any other reason | `sh: <name>: cannot execute` |
| a redirect target did not open | `sh: redirect: <path>` |

A child exits with status 1 if a redirect fails, 127 if the command is
missing, and 126 for other exec failures. The shell moves to the next command.

### The prompt and interrupts

In console mode the shell prints the absolute cwd followed by ` $ `, for
example `/tmp $ `. If `getcwd` fails, it prints `? $ `. The tty echoes the
input. Script mode prints no prompt.

The shell installs a persistent `SIGINT` handler with `sigaction()`
(`docs/kernel/signal.md` §4), so every `^C` at the prompt makes `read` return
`EINTR`: the shell discards the partial line, prints a newline and prompts
again. Without a persistent handler (for example, 0.11's one-shot `signal()`)
the default action would terminate the shell, and because the shell is init's
child and init exits with it, the machine would power off on `^C`.

`^D` on an empty line makes `read` return 0 and the shell exits with 0.

The handler is not inherited: `exec` resets the handler table
(`docs/kernel/signal.md` §3), so a program the shell runs keeps the default
`SIGINT` action.

### Exit status

The shell exits with the status of `exit`, or 0 when the input ended.

## 7. The coreutils

Command sources live in `user/src/coreutils/`. `user/src/bin/` holds test
programs and their helpers.

Eleven programs in `/bin`, plus the `cd` builtin. No program takes an option;
an unrecognised argument is treated as a path or an operand.

| program | behaviour | on failure |
|---|---|---|
| `ls [path]` | omitting the path lists the cwd. Directory entries are sorted by name, one per line, with `/` after directory names. A file prints its path | exits 1 |
| `pwd` | prints the absolute cwd | exits 1 |
| `cat [file...]` | copies each file to fd 1; with no argument it copies fd 0 | exits 1, after the files it did read |
| `mkdir <path>` | `mkdir(path, 0o755)` | exits 1 |
| `rm <path>` | `unlink(path, 0)`; a directory is an error, there is no `-r` | exits 1 |
| `rmdir <path>` | removes an empty directory | exits 1 |
| `cp <src> <dst>` | copies one regular file. A directory destination receives the source basename. An existing regular file is overwritten. Two paths to the same inode are rejected before truncation | exits 1 |
| `mv <src> <dst>` | renames one file or directory, replacing an existing file when `rename` allows it. If `dst` is a directory, the target is `dst` plus the source basename | exits 1 |
| `ln <old> <new>` | `link(old, new)`; there are no symbolic links | exits 1 |
| `echo [arg...]` | the arguments joined by one space, then a newline; no `-n`, no escape processing | — |
| `ps` | one `getprocinfo` call, then the header `PID PPID STATE NAME` and one line per process | — |

`ls` accepts at most one path. It skips `.` and `..`, which `getdents` returns
(`os/src/fs/inode.rs`, `OSInode::getdents`).

`ls`, `cat`, `mkdir`, `rm`, `rmdir`, `cp` and `mv` report file errors to
stderr with the command name, path and reason. Keep the destination path
stable during `cp` so the identity check and truncation see the same file.

`ps` prints the state letter and the name; the pid column is left-aligned to
four characters and the numbers are decimal.

## 8. The init process

`initproc` is pid 0, and its exit shuts the machine down
(`os/src/task/mod.rs`: `board::exit` on `IDLE_PID`). It runs two shells in
order:

1. `fork`; the child execs `/bin/sh` with `[/bin/sh, /etc/rc]`. The parent
   waits and ignores the status: a failing boot script must not stop the boot.
2. `fork`; the child execs `/bin/sh` with `[/bin/sh]`, the console shell.
3. The parent waits for the console shell, prints `init: shell exited <n>`,
   and exits with `<n>`.

Because `board::exit` maps a non-zero status to 1, the exit code itself is only
visible in that line; `make verify` reads it there (§9).

`exit` at the console therefore powers the machine off. `make run` starts it
again.

## 9. Tests

`user/src/bin/coreutils_test.rs` joins `usertests`, which becomes 81 cases. It
runs each program through `fork` + `exec` and checks its exit status, captured
output or effects on files. It needs no console input:

| case | check |
|---|---|
| `echo a b` | the file holds `a b\n` |
| `ls /dev` | the file holds `console`, `null` and `zero` in that order, one per line |
| `ls /dev /` | exits nonzero and produces no stdout |
| `cat /etc/rc` | the file equals `/etc/rc` byte for byte |
| `mkdir /t` then `ls /` | the listing holds `t/` |
| `rmdir /t` when `/t` contains `child` | exits nonzero and reports `Directory not empty` |
| `pwd` from `/t` | the file holds `/t` on its own line |
| `cp /cp-src /t/` | copies bytes to `/t/cp-src` without changing the source |
| `cp /cp-src /cp-link` where the paths share an inode | exits nonzero and preserves the source |
| `mv /mv-src /t` | replaces `/t/mv-src` and removes `/mv-src` |
| `ln /etc/rc /r` then `cat /r` | the output equals `/etc/rc` |
| `rm /r` then `cat /r` | `cat` exits nonzero |
| `ps` | the first line is `PID PPID STATE NAME` and a later line names `sh` |

The `usertests` row for `cat` names `/bin/cat`. `count_lines`, `user_shell`,
`initproc` and `usertests` stay out of the suite, as before; the shell is
covered by the boot phase below and by `coreutils_test`'s `ps` case.

`scripts/verify.sh` gains a `shell` phase beside `tty` and `signals`. It boots
the image normally — `initproc` runs `/etc/rc`, then the console shell — and
feeds the console:

```sh
echo hello
ls /dev
cd /dev
ls
echo pipe-ok | cat | cat
cat < /missing
junk1^Cjunk2^C
ps
exit 7
```

The phase checks QEMU status 1, `init: shell exited 7`, `rc: boot`, and
prompts before and after `cd`. It checks the `hello` and `pipe-ok` output
lines, single input echo, one failed redirection diagnostic, and one `sh` row
in the `ps` output. `verify/report.json` records the results in its `shell`
object. `--negative` skips this phase.

## 10. Deliberately not in M3.3

Job control: `^C` reaches only the process inside a console `read`, and the
shell is not reading while it waits for a child, so a running program cannot be
interrupted from the shell. Process groups, sessions and the controlling tty
are M3.5, and they give `^C` its real target. Until then `make run` starts a
program, waits for it, and the only way to stop a hung one is to restart QEMU.

`>>`, `&&`, `||`, quoting, variables, globbing, history, line editing: not
needed to use the system, and each one is a parser change rather than a line.
Recursive copying and deletion.

A C ABI on the libc: `spec/02` §5 extracts a module when it has a second
consumer or its own CI, and no C program exists to be that consumer.
