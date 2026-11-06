// SPDX-License-Identifier: GPL-3.0-only
//! Linux error numbers.
//!
//! A syscall returns the negated value: `-ENOENT` is `-2`. This is the set the
//! current calls can produce; a new call adds its numbers here.

/// Operation not permitted.
pub const EPERM: isize = -1;
/// No such file or directory.
pub const ENOENT: isize = -2;
/// No such process or thread.
pub const ESRCH: isize = -3;
/// Interrupted system call: the console read saw `^C`.
pub const EINTR: isize = -4;
/// No such device or address: a special file has no driver.
pub const ENXIO: isize = -6;
/// Argument list too long.
pub const E2BIG: isize = -7;
/// Executable format error.
pub const ENOEXEC: isize = -8;
/// Bad file descriptor.
pub const EBADF: isize = -9;
/// No child process.
pub const ECHILD: isize = -10;
/// Child or thread has not exited yet.
pub const EAGAIN: isize = -11;
/// Out of memory: the request would exceed or overlap the user address space.
pub const ENOMEM: isize = -12;
/// Permission denied.
pub const EACCES: isize = -13;
/// Bad address: the user pointer range is not mapped, not user-accessible, or
/// not writable where the kernel writes.
pub const EFAULT: isize = -14;
/// File exists.
pub const EEXIST: isize = -17;
/// A path component is not a directory.
pub const ENOTDIR: isize = -20;
/// Is a directory.
pub const EISDIR: isize = -21;
/// Invalid argument to a known syscall.
pub const EINVAL: isize = -22;
/// Illegal seek: the file is a pipe or a terminal.
pub const ESPIPE: isize = -29;
/// Numerical result out of range, such as a too-small `getcwd` buffer.
pub const ERANGE: isize = -34;
/// The deadlock detector refuses the request.
pub const EDEADLK: isize = -35;
/// A name longer than one directory entry.
pub const ENAMETOOLONG: isize = -36;
/// Unknown syscall id.
pub const ENOSYS: isize = -38;
/// Directory not empty.
pub const ENOTEMPTY: isize = -39;
