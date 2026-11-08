// SPDX-License-Identifier: GPL-3.0-only
//! The few string helpers the shell and the coreutils share
//! (docs/kernel/userland.md §5).

/// Parse a decimal integer, with an optional leading `-`; anything else is 0.
pub fn atoi(text: &str) -> i32 {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let mut value: i32 = 0;
    for byte in digits.bytes() {
        if !byte.is_ascii_digit() {
            break;
        }
        value = value * 10 + (byte - b'0') as i32;
    }
    if negative { -value } else { value }
}
