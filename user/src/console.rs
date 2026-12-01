// SPDX-License-Identifier: GPL-3.0-only
use core::fmt::{self, Write};

const STDIN: usize = 0;
const STDOUT: usize = 1;

use super::{read, write};

struct Stdout;

impl Write for Stdout {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        write(STDOUT, s.as_bytes());
        Ok(())
    }
}

/// A descriptor as a `core::fmt` sink, for a program that prints to a
/// redirected stream (docs/kernel/userland.md §5).
pub struct FdWriter(pub usize);

impl Write for FdWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        write(self.0, s.as_bytes());
        Ok(())
    }
}

/// Format `args` into descriptor `fd`.
pub fn fprintf(fd: usize, args: fmt::Arguments) {
    FdWriter(fd).write_fmt(args).unwrap();
}

/// Print the reason for a failed file operation and return exit status 1.
pub fn path_error(program: &str, path: &str) -> i32 {
    use super::errno::*;

    let reason = match errno() {
        EPERM => "Operation not permitted",
        ENOENT => "No such file or directory",
        EINTR => "Interrupted system call",
        ENXIO => "No such device or address",
        EBADF => "Bad file descriptor",
        EACCES => "Permission denied",
        EEXIST => "File exists",
        ENOTDIR => "Not a directory",
        EISDIR => "Is a directory",
        EINVAL => "Invalid argument",
        ENAMETOOLONG => "File name too long",
        ENOTEMPTY => "Directory not empty",
        _ => "Operation failed",
    };
    let path = path.trim_end_matches('\0');
    fprintf(2, format_args!("{program}: {path}: {reason}\n"));
    1
}

pub fn print(args: fmt::Arguments) {
    Stdout.write_fmt(args).unwrap();
}

#[macro_export]
macro_rules! print {
    ($fmt: literal $(, $($arg: tt)+)?) => {
        $crate::console::print(format_args!($fmt $(, $($arg)+)?));
    }
}

#[macro_export]
macro_rules! println {
    ($fmt: literal $(, $($arg: tt)+)?) => {
        $crate::console::print(format_args!(concat!($fmt, "\n") $(, $($arg)+)?));
    }
}

/// Result of reading one byte from standard input.
pub enum Input {
    /// One byte was read.
    Byte(u8),
    /// The read was interrupted by a signal (`EINTR`).
    Interrupted,
    /// End of file (or read error).
    Eof,
}

/// The next byte of standard input, distinguishing `EINTR` from EOF.
pub fn read_byte() -> Input {
    let mut c = [0u8; 1];
    let n = read(STDIN, &mut c);
    if n > 0 {
        Input::Byte(c[0])
    } else if n < 0 && super::errno() == super::EINTR {
        Input::Interrupted
    } else {
        Input::Eof
    }
}

/// The next byte of standard input, or `None` at end of file.
/// Retries on `EINTR`.
pub fn getchar() -> Option<u8> {
    loop {
        match read_byte() {
            Input::Byte(b) => return Some(b),
            Input::Interrupted => continue,
            Input::Eof => return None,
        }
    }
}
