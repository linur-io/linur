// SPDX-License-Identifier: GPL-3.0-only
use super::{PhysAddr, PhysPageNum};
use crate::config::{MEMORY_END, MEMORY_START, PAGE_SIZE};
use crate::sync::SpinMutex;
use core::fmt::{self, Debug, Formatter};

/// One byte per frame of board RAM, indexed by `ppn - first`: 0 is free, a
/// positive value is the owner count (docs/kernel/alloc.md §3).
const FRAME_MAP_LEN: usize = (MEMORY_END - MEMORY_START) / PAGE_SIZE;

/// The allocatable window and its byte map, under one lock.
struct FrameMap {
    first: usize,
    end: usize,
    map: [u8; FRAME_MAP_LEN],
}

impl FrameMap {
    const fn new() -> Self {
        Self {
            first: 0,
            end: 0,
            map: [0; FRAME_MAP_LEN],
        }
    }

    /// Adopt `[first, end)` as the allocatable window and clear its map.
    fn init(&mut self, first: usize, end: usize) {
        self.first = first;
        self.end = end;
        self.map.fill(0);
    }

    /// The highest free frame, the scan order 0.11's `get_free_page` uses.
    fn alloc(&mut self) -> Option<usize> {
        let mut ppn = self.end;
        while ppn > self.first {
            ppn -= 1;
            if self.map[ppn - self.first] == 0 {
                self.map[ppn - self.first] = 1;
                return Some(ppn);
            }
        }
        None
    }

    /// Drop one owner; the frame is free again once its count reaches 0.
    fn free(&mut self, ppn: usize) -> bool {
        if ppn < self.first || ppn >= self.end {
            return false;
        }
        let slot = &mut self.map[ppn - self.first];
        if *slot == 0 {
            return false;
        }
        *slot -= 1;
        true
    }
}

/// The map and the lock that used to live in the C module (docs/kernel/alloc.md §4).
static FRAME_MAP: SpinMutex<FrameMap> = SpinMutex::new(FrameMap::new());

pub struct FrameTracker {
    pub ppn: PhysPageNum,
}

impl FrameTracker {
    pub fn new(ppn: PhysPageNum) -> Self {
        // page cleaning
        let bytes_array = ppn.get_bytes_array();
        for i in bytes_array {
            *i = 0;
        }
        Self { ppn }
    }
}

impl Debug for FrameTracker {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_fmt(format_args!("FrameTracker:PPN={:#x}", self.ppn.0))
    }
}

impl Drop for FrameTracker {
    fn drop(&mut self) {
        frame_dealloc(self.ppn);
    }
}

pub fn init_frame_allocator() {
    unsafe extern "C" {
        safe fn ekernel();
    }
    let first = PhysAddr::from(linker_symbol_addr!(ekernel)).ceil().0;
    let end = PhysAddr::from(MEMORY_END).floor().0;
    FRAME_MAP.lock().init(first, end);
    println!("last {} Physical Frames.", end - first);
}

pub fn frame_alloc() -> Option<FrameTracker> {
    let ppn = FRAME_MAP.lock().alloc();
    ppn.map(|ppn| FrameTracker::new(PhysPageNum(ppn)))
}

pub fn frame_dealloc(ppn: PhysPageNum) {
    if !FRAME_MAP.lock().free(ppn.0) {
        panic!("Frame ppn={:#x} has not been allocated!", ppn.0);
    }
}

#[allow(unused)]
pub fn frame_allocator_test() {
    let mut v: alloc::vec::Vec<FrameTracker> = alloc::vec::Vec::new();
    for _ in 0..5 {
        let frame = frame_alloc().unwrap();
        println!("{:?}", frame);
        v.push(frame);
    }
    v.clear();
    for _ in 0..5 {
        let frame = frame_alloc().unwrap();
        println!("{:?}", frame);
        v.push(frame);
    }
    drop(v);
    println!("frame_allocator_test passed!");
}
