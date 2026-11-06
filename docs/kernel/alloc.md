# linur — the allocator modules (M2.6)

Status: interface contract for M2.6, revised after the `v0.2.0` pin. Read with
`spec/02` (M2.6), `spec/01` §2 and §5 (F4), `spec/03` §2, `spec/00` §3 (D8), and
`docs/writing.md`.

M2.6 gives the kernel its own heap allocator: a C leaf module in the repository
`linur-io/alloc`, mounted here at `alloc/`, replacing `buddy_system_allocator` in the
kernel heap and in the user heap. The physical page-frame allocator stays in the
kernel as Rust (`os/src/mm/frame_allocator.rs`): it reads `ekernel` and
`MEMORY_END`, it zeroes frames for page tables, and its sixty lines do not earn a
repository. D8 still permits C for leaf modules whose ABI stays under ten functions;
the first one is now the heap.

## 1. Scope

In: the C heap ABI and its data layout; the lock the module owns; the shared build
helper that compiles it for the kernel and for every user program; the submodule pin;
the Rust frame allocator that replaces the C one.

Out: a C frame allocator (removed from the module at `v0.2.0`; the frame allocator is
Rust again); the user-space libc's `malloc` (M3.3 — it will sit on top of this heap);
allocation statistics and OOM policy (M4.4); COW refcount operations on frames (M4.1).

## 2. The C ABI

| function | contract |
|---|---|
| `void lr_init(void *start, size_t size)` | Align `start` up to 16, drop a tail too small for a block, replace the free list with the new arena. Callable repeatedly; the kernel calls it once, the host tests once per case. |
| `void *lr_alloc(size_t size, size_t align)` | First fit over an address-ordered free list. Returns a payload aligned to `max(align, 16)`, or `NULL`. `size` is rounded up to 16. |
| `void lr_free(void *ptr)` | Insert the block back, coalescing with the previous and the next neighbour. `NULL` is a no-op; any other pointer must come from `lr_alloc`/`lr_realloc`. |
| `void *lr_realloc(void *ptr, size_t size, size_t align)` | `NULL` behaves as `lr_alloc`; `size == 0` frees and returns `NULL`. Otherwise shrink or grow in place when the payload address satisfies `align` and the neighbour allows it, else allocate, copy `min(old, new)`, free, and return the new pointer. On failure return `NULL` and leave the old block untouched. |

The prefix is `lr_` (`linur`); §8 records why the bare names cannot be used.

## 3. Data layout

A block header is two words (16 bytes on LP64): the whole block span including the
header, and the next free block. Headers live inside the heap, so the module needs no
storage of its own beyond the list head and the arena bounds.

- Payloads start at header + 16, which gives 16-byte alignment for free.
- `align > 16` is honoured by splitting the leading padding into its own free block.
  Block starts are 16-aligned, so the split never loses space: the smallest fragment
  is one 16-byte header, which cannot be allocated on its own and merges back with
  the block when it is freed.
- The list is sorted by address, one node per free block; `lr_free` and the in-place
  path of `lr_realloc` coalesce with both neighbours.
- `lr_realloc` splits the tail back into a free block when shrinking, absorbs an
  adjacent following free block when growing, and moves the payload only when neither
  is possible.

## 4. Lock and ownership

The module owns its state and its lock: one static free-list head, the arena bounds,
and a spin flag built from `__atomic_test_and_set`/`__atomic_clear`. Every entry point
takes the lock; there is no interrupt masking, the same semantics the Rust heap had
before it (traps run with interrupts disabled, and the scheduler switches only at the
end of a trap).

The arena belongs to the caller. The kernel passes its 2 MiB static `HEAP_SPACE`, each
user program passes its 32 KiB one. Nothing in the module allocates memory for itself,
and nothing outside the module keeps allocator state. The Rust side is a ~15-line
`GlobalAlloc` forwarder in `os/src/mm/heap_allocator.rs` and another in
`user/src/lib.rs`; `realloc` is forwarded too, so `Vec` growth reaches the in-place
path.

## 5. Build integration

`scripts/cc.rs` is included by `os/build.rs` and by `user/build.rs`; it finds a
compiler, compiles `../alloc/src/lr_alloc.c` for cargo's `TARGET`, and returns
`$OUT_DIR/alloc.o`, which each build script passes on as `cargo:rustc-link-arg`.
There is no `cc` crate and no archive. Both build scripts print
`cargo:rerun-if-changed` for the submodule, so a module change relinks the kernel and
all 93 user programs.

- Compiler: `CLANG` if set, else `clang`, else `clang-19` … `clang-22`. This host has no
  unversioned `clang`; the build scripts and `make preflight` both say so.
- Flags: `-std=c17 -O2 -Wall -Wextra -Werror -ffreestanding -fno-stack-protector
  -fno-pic -I../alloc/include`, plus `--target=riscv64-unknown-elf -march=rv64gc
  -mabi=lp64d -mcmodel=medany` for the kernel target and `--target=x86_64-unknown-none
  -mno-red-zone` for the compile-only check.
- The kernel build compiles only cargo's target; the module's own CI compiles both.

## 6. The submodule pin

`alloc/` is a submodule of `linur-io/alloc`, pinned to tag `v0.2.0`. The `v0.1.x` tags
hold the frame allocator this repository started with. `.gitmodules` uses the HTTPS
URL so CI's `actions/checkout` with `submodules: recursive` needs no SSH key.

The bump procedure:

1. in `linur-io/alloc`: commit, tag `v0.x.y`, push the tag;
2. in `linur`: `git -C alloc fetch --tags && git -C alloc checkout v0.x.y`;
3. `git add alloc` and commit with the reason for the bump.

A clone without submodules fails in `scripts/cc.rs` with a message naming
`git submodule update --init`, not with a linker error.

## 7. Tests

The module carries its own assert-based host test binary (`test/alloc_test.c`, run by
`make test` in that repository and by its CI with both `clang` and `gcc`): first
allocation, reuse, coalescing across three blocks, alignment 16 and 64, an unaligned
arena start, exhaustion, oversized requests, all five `realloc` paths, and 100k
randomized alloc/free/realloc rounds against a reference model. The kernel's
`scripts/verify.sh` runs that suite as one of its host tests.

The integration test is the existing `make verify`: the kernel boots, runs 77 tests,
and frees every heap block through the C module. The frame allocator is covered by the
same suite, because every process, page table and trap context allocates and frees
frames. A second check confirms the ABI is live: `lr_init`, `lr_alloc`, `lr_free` and
`lr_realloc` appear as unmangled symbols in the kernel image and in a user program
(`llvm-nm <image> | grep ' lr_'`).

## 8. Why the `lr_` prefix

`init`, `alloc`, `free` and `realloc` are C library names. Measured on this host
(clang-19, glibc):

- `realloc` is a builtin with a fixed prototype, so a three-argument `realloc` is an
  incompatible redeclaration: `-Werror` rejects it, and any translation unit that
  includes `<stdlib.h>` reports `conflicting types for 'realloc'`.
- `free` and `realloc` are plain global symbols. In a program that also links libc,
  the executable's definition takes over every direct call, including calls on
  pointers libc returned. A bare `free` of this module, given a libc pointer, wrote
  zero over glibc's chunk size (`before=0x51 after=0`) and the program kept running.

The kernel and user images contain no unmangled `init`/`alloc`/`free`/`realloc` today,
so a freestanding image alone would link; the collision appears in the host tests, in
any consumer that links libc, and in the user-space libc of M3.3. `heap_` was the C
frame module's prefix; `lr_` is the project prefix and costs three characters per call.

## 9. Removal ledger

`buddy_system_allocator` and `spin 0.7.2` left the graph when the Rust heap was written
(M2.6); the `heap` crate left it when the heap moved into this C module. `spin 0.9.9`
remains through `lazy_static` (open D7 gap, `DEPENDENCIES.md`). `deny.toml` bans
`buddy_system_allocator`.
