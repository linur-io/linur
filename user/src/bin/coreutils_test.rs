// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! The coreutils of docs/kernel/userland.md §9: each program runs in a child
//! with its output redirected to a file, and the file is compared byte for
//! byte. No case needs console input.

extern crate alloc;

#[macro_use]
extern crate user_lib;

use alloc::vec::Vec;
use user_lib::console::fprintf;
use user_lib::{OpenFlags, close, fork, open, read, unlink, waitpid};

const NAME: &str = "coreutils_test";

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

/// Run `path` with `args`, stdout redirected to `output`; returns its exit code.
fn run(path: &str, args: &[&str], output: &str) -> i32 {
    run_with_output(path, args, output, 1)
}

/// Run a program, capturing its descriptor `target` in `output`.
fn run_with_output(path: &str, args: &[&str], output: &str, target: usize) -> i32 {
    let pid = fork();
    if pid == 0 {
        let mut out_path = Vec::new();
        out_path.extend_from_slice(output.as_bytes());
        out_path.push(0);
        let fd = open(
            core::str::from_utf8(&out_path).unwrap(),
            OpenFlags::CREATE | OpenFlags::WRONLY | OpenFlags::TRUNC,
            0o666,
        );
        if fd >= 0 {
            user_lib::dup2(fd as usize, target);
            close(fd as usize);
        }
        // Every string the kernel reads is a C string, so the program path
        // carries its NUL; the arguments already do.
        let mut c_path = Vec::new();
        c_path.extend_from_slice(path.as_bytes());
        c_path.push(0);
        let mut pointers: Vec<*const u8> = args.iter().map(|arg| arg.as_ptr()).collect();
        pointers.push(core::ptr::null());
        user_lib::exec(core::str::from_utf8(&c_path).unwrap(), pointers.as_slice());
        user_lib::exit(127);
    }
    let mut status = 0;
    waitpid(pid as usize, &mut status);
    status
}

/// The whole file at `path`, or an empty vector when it does not open.
fn slurp(path: &str) -> Vec<u8> {
    let mut c_path = Vec::new();
    c_path.extend_from_slice(path.as_bytes());
    c_path.push(0);
    let fd = open(core::str::from_utf8(&c_path).unwrap(), OpenFlags::RDONLY, 0);
    if fd < 0 {
        return Vec::new();
    }
    let fd = fd as usize;
    let mut data = Vec::new();
    let mut buffer = [0u8; 512];
    loop {
        let len = read(fd, &mut buffer);
        if len <= 0 {
            break;
        }
        data.extend_from_slice(&buffer[..len as usize]);
    }
    close(fd);
    data
}

/// Whether the lines of `data` hold `name` on its own line.
fn has_line(data: &[u8], name: &str) -> bool {
    core::str::from_utf8(data)
        .map(|text| text.lines().any(|line| line == name))
        .unwrap_or(false)
}

#[unsafe(no_mangle)]
pub fn main() -> i32 {
    let mut tally = Tally::new();

    // echo
    run("/bin/echo", &["echo\0", "a\0", "b\0"], "echo.out");
    tally.check("echo joins its arguments", slurp("echo.out") == b"a b\n");

    run("/bin/ls", &["ls\0", "/dev\0"], "ls.out");
    tally.check(
        "ls lists the devices by name and skips . and ..",
        slurp("ls.out") == b"console\nnull\nzero\n",
    );
    tally.check(
        "ls rejects extra paths",
        run("/bin/ls", &["ls\0", "/dev\0", "/\0"], "ls.out") != 0 && slurp("ls.out").is_empty(),
    );

    // cat
    run("/bin/cat", &["cat\0", "/etc/rc\0"], "cat.out");
    tally.check("cat copies the file", slurp("cat.out") == slurp("/etc/rc"));

    // mkdir: /tmp belongs to /etc/rc, so this case creates its own directory
    // in the root and looks for it there.
    run("/bin/mkdir", &["mkdir\0", "/t\0"], "mkdir.out");
    run("/bin/ls", &["ls\0", "/\0"], "root.out");
    tally.check(
        "ls marks the directory created by mkdir",
        has_line(&slurp("root.out"), "t/"),
    );

    for (command, path, expected) in [
        (
            "ls",
            "/etc/rc/child\0",
            "ls: /etc/rc/child: Not a directory\n",
        ),
        (
            "cat",
            "/etc/rc/child\0",
            "cat: /etc/rc/child: Not a directory\n",
        ),
        ("mkdir", "/t\0", "mkdir: /t: File exists\n"),
        ("rm", "/t\0", "rm: /t: Is a directory\n"),
    ] {
        let program = alloc::format!("/bin/{command}");
        let arg0 = alloc::format!("{command}\0");
        let status = run_with_output(&program, &[&arg0, path], "error.out", 2);
        tally.check(
            command,
            status != 0 && slurp("error.out") == expected.as_bytes(),
        );
    }
    unlink("error.out\0");

    run("/bin/mkdir", &["mkdir\0", "/t/child\0"], "mkdir.out");
    let status = run_with_output("/bin/rmdir", &["rmdir\0", "/t\0"], "error.out", 2);
    tally.check(
        "rmdir reports a nonempty directory",
        status != 0 && slurp("error.out") == b"rmdir: /t: Directory not empty\n",
    );
    let mut info = user_lib::Stat::default();
    tally.check(
        "rmdir removes an empty directory",
        run("/bin/rmdir", &["rmdir\0", "/t/child\0"], "rmdir.out") == 0
            && user_lib::stat("/t/child\0", &mut info) < 0,
    );
    unlink("error.out\0");

    user_lib::link("/etc/rc\0", "/mv-src\0");
    user_lib::link("echo.out\0", "/t/mv-src\0");
    let status = run("/bin/mv", &["mv\0", "/mv-src\0", "/t\0"], "mv.out");
    tally.check(
        "mv relocates the source and replaces the file in the target directory",
        status == 0
            && user_lib::stat("/mv-src\0", &mut info) < 0
            && slurp("/t/mv-src") == slurp("/etc/rc"),
    );
    unlink("/mv-src\0");
    unlink("/t/mv-src\0");
    unlink("mv.out\0");

    let data = [0xa5; 1025];
    let fd = user_lib::creat("/cp-src\0", 0o644) as usize;
    let source_written = user_lib::write(fd, &data) == data.len() as isize;
    close(fd);
    let status = run("/bin/cp", &["cp\0", "/cp-src\0", "/t/\0"], "cp.out");
    tally.check(
        "cp copies a regular file into a directory",
        source_written && status == 0 && slurp("/t/cp-src") == data,
    );
    let status = run("/bin/cp", &["cp\0", "/etc/rc\0", "/t/cp-src\0"], "cp.out");
    tally.check(
        "cp overwrites and truncates an existing regular file",
        status == 0 && slurp("/t/cp-src") == slurp("/etc/rc"),
    );
    let linked = user_lib::link("/cp-src\0", "/cp-link\0") == 0;
    for target in ["/cp-src\0", "/cp-link\0"] {
        let status = run_with_output("/bin/cp", &["cp\0", "/cp-src\0", target], "cp.out", 2);
        let target = target.trim_end_matches('\0');
        let error = alloc::format!("cp: /cp-src and {target} are the same file\n");
        tally.check(
            "cp preserves the source when both paths name the same file",
            linked
                && status == 1
                && slurp("cp.out") == error.as_bytes()
                && slurp("/cp-src") == data,
        );
    }
    for path in ["/cp-src\0", "/cp-link\0", "/t/cp-src\0", "cp.out\0"] {
        unlink(path);
    }

    // pwd inherits the working directory of its caller.
    user_lib::chdir("/t\0");
    let status = run("/bin/pwd", &["pwd\0"], "/pwd.out");
    user_lib::chdir("/\0");
    tally.check(
        "pwd prints the current directory",
        status == 0 && slurp("pwd.out") == b"/t\n",
    );
    unlink("pwd.out\0");

    // ln
    run("/bin/ln", &["ln\0", "/etc/rc\0", "/r\0"], "ln.out");
    run("/bin/cat", &["cat\0", "/r\0"], "link.out");
    tally.check("ln links the file", slurp("link.out") == slurp("/etc/rc"));

    // rm
    run("/bin/rm", &["rm\0", "/r\0"], "rm.out");
    tally.check(
        "rm removes the file",
        run("/bin/cat", &["cat\0", "/r\0"], "gone.out") != 0,
    );

    // ps
    run("/bin/ps", &["ps\0"], "ps.out");
    let table = slurp("ps.out");
    let first_line = core::str::from_utf8(&table)
        .ok()
        .and_then(|text| text.lines().next())
        .unwrap_or("");
    tally.check("ps prints its header", first_line == "PID PPID STATE NAME");
    tally.check(
        "ps names the child",
        core::str::from_utf8(&table)
            .map(|text| text.lines().any(|line| line.ends_with(" ps")))
            .unwrap_or(false),
    );

    // Leave the image as it was found.
    run("/bin/rmdir", &["rmdir\0", "/t\0"], "rmdir.out");
    for name in [
        "echo.out",
        "ls.out",
        "cat.out",
        "mkdir.out",
        "root.out",
        "ln.out",
        "link.out",
        "rm.out",
        "rmdir.out",
        "gone.out",
        "ps.out",
    ] {
        let mut path = Vec::new();
        path.extend_from_slice(name.as_bytes());
        path.push(0);
        unlink(core::str::from_utf8(&path).unwrap());
    }
    let _ = fprintf;
    tally.result()
}
