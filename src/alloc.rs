//! Opening artwork takes hundreds of megabytes for a moment. macOS and glibc keep freed blocks of that
//! size in case they are wanted again; giving each its own mapping returns it the instant it is freed.

use std::alloc::{GlobalAlloc, Layout, System};

struct Alloc;

#[global_allocator]
static ALLOC: Alloc = Alloc;

fn large(l: &Layout) -> bool {
    l.size() >= 1 << 20 && l.align() <= 4096
}

// SAFETY: every block is released the way it was obtained, since a block's layout decides both.
unsafe impl GlobalAlloc for Alloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if !large(&l) {
            return unsafe { System.alloc(l) };
        }
        let (access, kind) = (libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANON);
        let p = unsafe { libc::mmap(std::ptr::null_mut(), l.size(), access, kind, -1, 0) };
        if p == libc::MAP_FAILED { std::ptr::null_mut() } else { p.cast() }
    }

    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        // Fresh mappings are zero already.
        if large(&l) { unsafe { self.alloc(l) } } else { unsafe { System.alloc_zeroed(l) } }
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if large(&l) {
            unsafe { libc::munmap(p.cast(), l.size()) };
        } else {
            unsafe { System.dealloc(p, l) };
        }
    }

    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        let new = unsafe { Layout::from_size_align_unchecked(size, l.align()) };
        if !large(&l) && !large(&new) {
            return unsafe { System.realloc(p, l, size) };
        }
        let q = unsafe { self.alloc(new) };
        if !q.is_null() {
            unsafe {
                std::ptr::copy_nonoverlapping(p, q, l.size().min(size));
                self.dealloc(p, l);
            }
        }
        q
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn blocks_keep_their_content_as_they_grow_and_shrink() {
        let mut v: Vec<u32> = vec![];
        for i in 0..3_000_000 {
            v.push(i); // crosses from small to large
        }
        assert!(v.iter().enumerate().all(|(i, x)| i as u32 == *x));
        v.truncate(1000);
        v.shrink_to_fit(); // and back
        assert!(v.iter().enumerate().all(|(i, x)| i as u32 == *x));
        assert!(vec![0_u8; 5_000_001].iter().all(|b| *b == 0));
    }
}
