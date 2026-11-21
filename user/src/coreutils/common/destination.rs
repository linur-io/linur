// SPDX-License-Identifier: GPL-3.0-only

use alloc::borrow::Cow;
use user_lib::{ENOENT, S_IFDIR, S_IFMT, Stat, errno, stat};

/// Resolve a directory operand to the destination inside it.
pub fn resolve<'a>(src: &str, dst: &'a str) -> Result<Cow<'a, str>, ()> {
    let mut info = Stat::default();
    let path = dst.trim_end_matches('\0');
    if stat(dst, &mut info) < 0 {
        if errno() != ENOENT || path.ends_with('/') {
            return Err(());
        }
    } else if info.mode & S_IFMT == S_IFDIR {
        let source = src.trim_end_matches('\0').trim_end_matches('/');
        let basename = source.rsplit('/').next().unwrap();
        return Ok(Cow::Owned(alloc::format!(
            "{}/{basename}\0",
            path.trim_end_matches('/')
        )));
    }
    Ok(Cow::Borrowed(dst))
}
