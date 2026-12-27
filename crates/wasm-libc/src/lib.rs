//! The C library functions libwebp and libdeflate need in the browser build, where Rust has none:
//! memory from Rust's allocator, and sorting. The headers in `scripts/wasm-c/include` name them. (Rust's own
//! runtime has `memcpy`, `log`, `pow` and the like.) Compiled for tests too, unused elsewhere.
#![cfg(any(target_arch = "wasm32", test))]

use std::alloc::{Layout, alloc, alloc_zeroed, dealloc};
use std::ffi::{c_int, c_void};

/// In front of each block: its whole size, which `free` isn't told. As large as the strictest
/// alignment C expects, so that what follows has it.
const HEAD: usize = 16;

fn block(size: usize, zeroed: bool) -> *mut c_void {
    let Some(layout) = size.checked_add(HEAD).and_then(|n| Layout::from_size_align(n, HEAD).ok()) else {
        return std::ptr::null_mut();
    };
    // SAFETY: the layout isn't empty. The size is written within the new block, aligned.
    unsafe {
        let p = if zeroed { alloc_zeroed(layout) } else { alloc(layout) };
        if p.is_null() {
            return std::ptr::null_mut();
        }
        p.cast::<usize>().write(layout.size());
        p.add(HEAD).cast()
    }
}

#[unsafe(no_mangle)]
extern "C" fn firecraft_malloc(size: usize) -> *mut c_void {
    block(size, false)
}

#[unsafe(no_mangle)]
extern "C" fn firecraft_calloc(count: usize, size: usize) -> *mut c_void {
    count.checked_mul(size).map_or(std::ptr::null_mut(), |n| block(n, true))
}

/// # Safety
/// `p` is null or came from the functions above, and wasn't freed yet.
#[unsafe(no_mangle)]
unsafe extern "C" fn firecraft_free(p: *mut c_void) {
    if p.is_null() {
        return;
    }
    // SAFETY: a block of ours starts `HEAD` before it, with its size, and had this alignment.
    unsafe {
        let start = p.cast::<u8>().sub(HEAD);
        let size = start.cast::<usize>().read();
        dealloc(start, Layout::from_size_align_unchecked(size, HEAD));
    }
}

type Compare = unsafe extern "C" fn(*const c_void, *const c_void) -> c_int;

/// Keeps equal elements in their order, as glibc does, so that files come out as on Linux.
///
/// # Safety
/// `base` has `count` elements of `size` bytes, and `compare` compares two of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn firecraft_qsort(base: *mut c_void, count: usize, size: usize, compare: Compare) {
    if count < 2 || size == 0 {
        return;
    }
    let base = base.cast::<u8>();
    // SAFETY: only elements within the caller's array are read and written, `sorted` is apart from
    // it, and it stays as it was while `compare` is given its elements.
    unsafe {
        let mut order: Vec<usize> = (0..count).collect();
        order.sort_by(|&a, &b| compare(base.add(a * size).cast(), base.add(b * size).cast()).cmp(&0));
        let mut sorted = Vec::with_capacity(count * size);
        for i in order {
            sorted.extend_from_slice(std::slice::from_raw_parts(base.add(i * size), size));
        }
        std::ptr::copy_nonoverlapping(sorted.as_ptr(), base, sorted.len());
    }
}

/// Call this from a crate with C code: a crate nothing is used of isn't linked.
pub fn link() {
    std::hint::black_box(firecraft_malloc as extern "C" fn(usize) -> *mut c_void);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_aligned_cleared_and_freed() {
        for size in [0, 1, 7, 16, 1000, 1 << 20] {
            let p = firecraft_calloc(size, 1).cast::<u8>();
            assert!(!p.is_null() && p.addr() % 16 == 0);
            // SAFETY: `size` bytes, cleared.
            unsafe {
                assert!(std::slice::from_raw_parts(p, size).iter().all(|&b| b == 0));
                p.write_bytes(0xAA, size);
                firecraft_free(p.cast());
            }
        }
        assert!(firecraft_calloc(usize::MAX, 2).is_null());
        assert!(firecraft_malloc(usize::MAX).is_null());
        // SAFETY: null is allowed.
        unsafe { firecraft_free(std::ptr::null_mut()) };
    }

    #[test]
    fn sorts_and_keeps_equal_elements_in_order() {
        /// By the first number of a pair.
        unsafe extern "C" fn first(a: *const c_void, b: *const c_void) -> c_int {
            // SAFETY: elements of the array below.
            unsafe { *a.cast::<u32>() as c_int - *b.cast::<u32>() as c_int }
        }
        let mut v: Vec<[u32; 2]> = (0..100).map(|i| [(i * 37) % 10, i]).collect();
        let mut want = v.clone();
        want.sort_by_key(|p| p[0]);
        // SAFETY: 100 elements of 8 bytes.
        unsafe { firecraft_qsort(v.as_mut_ptr().cast(), v.len(), 8, first) };
        assert_eq!(v, want);
    }
}
