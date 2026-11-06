// SPDX-License-Identifier: GPL-3.0-only
use crate::config::KERNEL_HEAP_SIZE;
use core::alloc::{GlobalAlloc, Layout};
use core::ptr::addr_of_mut;

// The C heap's ABI (alloc/include/lr_alloc.h, docs/kernel/alloc.md §2).
unsafe extern "C" {
    fn lr_init(start: *mut u8, size: usize);
    fn lr_alloc(size: usize, align: usize) -> *mut u8;
    fn lr_free(ptr: *mut u8);
    fn lr_realloc(ptr: *mut u8, size: usize, align: usize) -> *mut u8;
}

/// The kernel's face of the C heap; the module owns the list and the lock.
struct LrHeap;

unsafe impl GlobalAlloc for LrHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { lr_alloc(layout.size(), layout.align()) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        unsafe { lr_free(ptr) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        unsafe { lr_realloc(ptr, new_size, layout.align()) }
    }
}

#[global_allocator]
static HEAP: LrHeap = LrHeap;

/// heap space ([u8; KERNEL_HEAP_SIZE])
static mut HEAP_SPACE: [u8; KERNEL_HEAP_SIZE] = [0; KERNEL_HEAP_SIZE];

pub fn init_heap() {
    unsafe {
        lr_init(addr_of_mut!(HEAP_SPACE) as *mut u8, KERNEL_HEAP_SIZE);
    }
}

#[allow(unused)]
pub fn heap_test() {
    use alloc::boxed::Box;
    use alloc::vec::Vec;
    unsafe extern "C" {
        safe fn sbss();
        safe fn ebss();
    }
    let bss_range = linker_symbol_addr!(sbss)..linker_symbol_addr!(ebss);
    let a = Box::new(5);
    assert_eq!(*a, 5);
    assert!(bss_range.contains(&(a.as_ref() as *const _ as usize)));
    drop(a);
    let mut v: Vec<usize> = Vec::new();
    for i in 0..500 {
        v.push(i);
    }
    for (i, val) in v.iter().take(500).enumerate() {
        assert_eq!(*val, i);
    }
    assert!(bss_range.contains(&(v.as_ptr() as usize)));
    drop(v);
    println!("heap_test passed!");
}
