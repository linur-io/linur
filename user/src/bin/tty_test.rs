// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! Booted alone with a fed console (docs/kernel/tty.md §8): every case is one
//! read of descriptor 0, and the last read is interrupted by `^C`.

#[macro_use]
extern crate user_lib;

use user_lib::read;

const NAME: &str = "tty_test";

/// Counts expectations; a failed one prints which case broke, and the exit code
/// is 0 only when every one held.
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

/// One read of the console.
fn line(buf: &mut [u8]) -> usize {
    read(0, buf) as usize
}

#[unsafe(no_mangle)]
pub fn main() -> i32 {
    let mut t = Tally::new();
    let mut buf = [0u8; 64];

    let n = line(&mut buf);
    t.check("canonical line", n == 6 && &buf[..6] == &b"hello\n"[..]);

    let n = line(&mut buf);
    t.check("icrnl", n == 5 && &buf[..5] == &b"crlf\n"[..]);

    let n = line(&mut buf);
    t.check("erase", n == 3 && &buf[..3] == &b"ac\n"[..]);

    let n = line(&mut buf);
    t.check("kill", n == 3 && &buf[..3] == &b"ok\n"[..]);

    let n = line(&mut buf);
    t.check("eof half line", n == 4 && &buf[..4] == &b"tail"[..]);

    let n = line(&mut buf);
    t.check("eof empty line", n == 0);

    let code = t.result();
    println!("{}: blocked for ^C", NAME);
    let _ = line(&mut buf);
    code
}
