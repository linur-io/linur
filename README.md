# linur

linur is a Rust kernel that boots to an interactive shell on RISC-V in QEMU. It aims to reproduce the user-visible capabilities of Linux 0.11.

## Kernel features

- **Memory management.** Per-process Sv39 address spaces, physical frame allocation, and fixed-address anonymous `mmap`. [Memory management](os/src/mm) · [Memory syscalls](os/src/syscall/mm.rs)
- **Processes and scheduling.** `fork`, `execve`, and `waitpid`, with static ELF64 loading and preemptive stride scheduling. [Process syscalls](os/src/syscall/process.rs) · [Scheduler](os/src/task/manager.rs)
- **Traps and system calls.** A RISC-V trampoline switches between user and kernel address spaces. The trap handler dispatches syscalls, handles timer interrupts, and raises signals for user faults. Syscalls use Linux RISC-V numbers where applicable and return `-errno` on failure. [Trap handler](os/src/trap/mod.rs) · [Syscall ABI](docs/kernel/syscall.md)
- **Filesystems and block I/O.** The VFS resolves paths and checks permissions. The filesystem uses a write-back cache backed by a VirtIO-MMIO block driver. [VFS](docs/kernel/vfs.md) · [Block I/O](docs/kernel/block.md)

## Demo

![demo](./rec.gif)

## Quick start

Install Rustup, Make, Clang, and `qemu-system-riscv64` 7 or later. Rustup reads the project toolchain configuration for the required components and RISC-V target. [Rust toolchain](rust-toolchain.toml)

From the repository root, initialize the allocator and filesystem submodules, then build and boot the kernel.

```sh
git submodule update --init
make -C os run
```

Press `Ctrl-A` then `x` to quit QEMU. Once Cargo has cached the dependencies, set `CARGO_NET_OFFLINE=true` to build offline.

## Verification

Install `qemu-system-x86_64` and add the extra Rust target for the full suite.

```sh
rustup target add x86_64-unknown-none
make verify
```

`make verify` runs host tests for the allocator, filesystem, and ELF parser and boots RISC-V in QEMU for user-space tests and shell checks. The x86_64 check covers minimal boot through long mode, serial output, and a clean QEMU exit. The verification report is written to `verify/report.json`. [GitHub Actions](https://github.com/linur-io/linur/actions/workflows/ci.yml)

To boot just the RISC-V user-space test suite, run `make -C os run TEST=1`.

## Documentation

- Planned development and Linux 0.11 parity. [Roadmap](docs/spec/02-roadmap.md) · [Parity checklist](docs/spec/03-parity-checklist.md)
- Panic traces, serial logs, and recipes for GDB and the QEMU monitor. [Debugging guide](docs/guides/debugging.md)

## License

GPL-3.0-only. [LICENSE](LICENSE) · [NOTICE](NOTICE)
