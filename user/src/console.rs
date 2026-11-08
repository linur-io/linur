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

/// The next byte of standard input, or `None` at end of file.
pub fn getchar() -> Option<u8> {
    let mut c = [0u8; 1];
    if read(STDIN, &mut c) == 0 {
        None
    } else {
        Some(c[0])
    }
}
