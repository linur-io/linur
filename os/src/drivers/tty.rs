// SPDX-License-Identifier: GPL-3.0-only
//! The console tty and its canonical line discipline (docs/kernel/tty.md §4–§6).

use super::dev::CONSOLE;
use super::uart;
use crate::errno::EINTR;
use crate::fs::{File, S_IFCHR, Stat};
use crate::mm::UserBuffer;
use crate::sync::UPSafeCell;
use crate::task::signal::{SIGINT, SIGQUIT};
use crate::task::{raise_signal, suspend_current_and_run_next};
use lazy_static::*;

/// The largest canonical line, 0.11's queue size (docs/kernel/tty.md §4).
const LINE_MAX: usize = 1024;

/// Erase: delete one byte of the line being edited.
const ERASE: u8 = 0x7f;
/// Kill: discard the line being edited.
const KILL: u8 = 0x15;
/// End of file: deliver the line, or an empty line.
const EOF: u8 = 0x04;
/// Interrupt: signal the reading process.
const INTR: u8 = 0x03;
/// Quit: signal the reading process with `SIGQUIT`.
const QUIT: u8 = 0x1c;
/// Suspend: ignored, as in 0.11.
const SUSP: u8 = 0x1a;

/// Byte-level I/O backend beneath the canonical tty line discipline.
pub trait TtyBackend {
    /// Emit one output byte (user write or line-discipline echo).
    fn put_byte(&mut self, byte: u8);
    /// Poll one input byte if available.
    fn poll_byte(&mut self) -> Option<u8>;
}

/// NS16550A serial UART backend (M3.1).
pub struct UartBackend;

impl TtyBackend for UartBackend {
    fn put_byte(&mut self, byte: u8) {
        uart::put_byte(byte);
    }

    fn poll_byte(&mut self) -> Option<u8> {
        uart::poll_byte()
    }
}

/// The console tty: the line being edited, completion flag, and active backend.
struct Tty {
    buf: [u8; LINE_MAX],
    len: usize,
    ready: bool,
    backend: UartBackend,
}

lazy_static! {
    static ref TTY: UPSafeCell<Tty> = unsafe {
        UPSafeCell::new(Tty {
            buf: [0; LINE_MAX],
            len: 0,
            ready: false,
            backend: UartBackend,
        })
    };
}

/// The console tty as an open file.
pub struct TtyFile {
    readable: bool,
    writable: bool,
}

impl TtyFile {
    /// A console descriptor with the mode it was opened with.
    pub fn new(readable: bool, writable: bool) -> Self {
        Self { readable, writable }
    }
}

impl File for TtyFile {
    fn readable(&self) -> bool {
        self.readable
    }

    fn writable(&self) -> bool {
        self.writable
    }

    fn read(&self, mut user_buf: UserBuffer) -> Result<usize, isize> {
        let n = user_buf.len();
        if n == 0 {
            return Ok(0);
        }
        loop {
            let outcome = {
                let mut tty = TTY.exclusive_access();
                if tty.ready {
                    if tty.len == 0 {
                        tty.ready = false;
                        return Ok(0);
                    }
                    let take = n.min(tty.len);
                    copy_out(&mut user_buf, &tty.buf[..take]);
                    if take < tty.len {
                        let len = tty.len;
                        tty.buf.copy_within(take..len, 0);
                        tty.len = len - take;
                    } else {
                        tty.len = 0;
                        tty.ready = false;
                    }
                    return Ok(take);
                }
                tty.backend.poll_byte().map(|byte| feed(&mut tty, byte))
            };
            match outcome {
                Some(Ok(())) => {}
                Some(Err(signo)) => {
                    raise_signal(signo);
                    return Err(EINTR);
                }
                None => suspend_current_and_run_next(),
            }
        }
    }

    fn write(&self, user_buf: UserBuffer) -> Result<usize, isize> {
        let mut tty = TTY.exclusive_access();
        for buffer in user_buf.buffers.iter() {
            for &byte in buffer.iter() {
                tty.backend.put_byte(byte);
            }
        }
        Ok(user_buf.len())
    }

    fn stat(&self) -> Result<Stat, isize> {
        Ok(Stat {
            st_dev: 1,
            st_mode: S_IFCHR | 0o666,
            st_nlink: 1,
            st_rdev: CONSOLE as u64,
            st_blksize: 512,
            ..Default::default()
        })
    }
}

/// Copy the front of `bytes` into the user buffers, front to back.
fn copy_out(user_buf: &mut UserBuffer, bytes: &[u8]) {
    let mut written = 0;
    for buffer in user_buf.buffers.iter_mut() {
        let room = buffer.len().min(bytes.len() - written);
        let target: &mut [u8] = &mut buffer[..room];
        target.copy_from_slice(&bytes[written..written + room]);
        written += room;
        if written == bytes.len() {
            break;
        }
    }
}

/// Feed one byte to the line discipline; `Err(signo)` interrupts the read.
fn feed(tty: &mut Tty, byte: u8) -> Result<(), usize> {
    match byte {
        b'\n' | b'\r' => {
            if tty.len < LINE_MAX {
                tty.buf[tty.len] = b'\n';
                tty.len += 1;
            }
            tty.ready = true;
            tty.backend.put_byte(b'\r');
            tty.backend.put_byte(b'\n');
        }
        ERASE => {
            if tty.len > 0 {
                tty.len -= 1;
                tty.backend.put_byte(0x08);
                tty.backend.put_byte(b' ');
                tty.backend.put_byte(0x08);
            }
        }
        KILL => {
            tty.len = 0;
            tty.backend.put_byte(b'\r');
            tty.backend.put_byte(b'\n');
        }
        EOF => tty.ready = true,
        INTR => {
            tty.len = 0;
            tty.ready = false;
            return Err(SIGINT);
        }
        QUIT => {
            tty.len = 0;
            tty.ready = false;
            return Err(SIGQUIT);
        }
        SUSP => {}
        _ => {
            if tty.len < LINE_MAX {
                tty.buf[tty.len] = byte;
                tty.len += 1;
                tty.backend.put_byte(byte);
            }
        }
    }
    Ok(())
}
