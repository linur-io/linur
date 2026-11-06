// SPDX-License-Identifier: GPL-3.0-only
//! The NS16550A UART behind the console (docs/kernel/tty.md §3).

use crate::board::UART0;

/// Receive buffer / transmit holding register.
const RBR_THR: usize = 0;
/// Divisor latch, low byte; written while `LCR` bit 7 is set.
const DLL: usize = 0;
/// Interrupt enable register.
const IER: usize = 1;
/// Divisor latch, high byte.
const DLM: usize = 1;
/// FIFO control register.
const FCR: usize = 2;
/// Line control register.
const LCR: usize = 3;
/// Line status register.
const LSR: usize = 5;

/// `LSR` bit 0: a received byte waits in `RBR`.
const LSR_DATA_READY: u8 = 1 << 0;
/// `LSR` bit 5: the transmitter holding register is empty.
const LSR_THR_EMPTY: u8 = 1 << 5;

fn read(offset: usize) -> u8 {
    unsafe { ((UART0 + offset) as *const u8).read_volatile() }
}

fn write(offset: usize, value: u8) {
    unsafe { ((UART0 + offset) as *mut u8).write_volatile(value) }
}

/// Bring the UART up: 115200 8N1, FIFOs on, interrupts off.
pub fn init() {
    write(IER, 0x00);
    write(LCR, 0x80);
    // Divisor 1: 115200 baud from the 1.8432 MHz reference. QEMU ignores it.
    write(DLL, 1);
    write(DLM, 0);
    write(LCR, 0x03);
    write(FCR, 0x07);
}

/// Write one byte, waiting for the transmitter to be empty.
#[allow(dead_code)] // the console tty calls this once it lands
pub fn put_byte(byte: u8) {
    while read(LSR) & LSR_THR_EMPTY == 0 {}
    write(RBR_THR, byte);
}

/// The byte waiting in the receive register, if any.
#[allow(dead_code)] // the console tty calls this once it lands
pub fn poll_byte() -> Option<u8> {
    (read(LSR) & LSR_DATA_READY != 0).then(|| read(RBR_THR))
}
