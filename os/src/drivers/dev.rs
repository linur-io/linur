// SPDX-License-Identifier: GPL-3.0-only
//! Major/minor dispatch for character and block devices (docs/kernel/tty.md §2).

use super::tty::TtyFile;
use crate::fs::File;
use alloc::sync::Arc;

/// `/dev/console`: major 5, minor 1.
pub const CONSOLE: u32 = (5 << 8) | 1;

/// Open the device `dev`; `None` means no driver backs it, which open reports as ENXIO.
pub fn open(dev: u32, readable: bool, writable: bool) -> Option<Arc<dyn File>> {
    match dev {
        CONSOLE => Some(Arc::new(TtyFile::new(readable, writable))),
        _ => None,
    }
}
