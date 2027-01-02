// Lattice's test of the fix the board core takes from quiet.md.

//! A file with a number too large to draw: drawing it must end. The test's
//! allocations are capped, so a loop that fills memory ends this binary and
//! not the machine.

// ponytail: one test in the binary, so the cap needs no bookkeeping per test.
use lattice_board_core::board::shape::generate_element_shape;
use lattice_board_core::whiteboard::Board;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

const LIMIT: usize = 512 << 20;
static HELD: AtomicUsize = AtomicUsize::new(0);
struct Capped;
unsafe impl GlobalAlloc for Capped {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if HELD.fetch_add(layout.size(), Relaxed) + layout.size() > LIMIT {
            HELD.fetch_sub(layout.size(), Relaxed);
            return std::ptr::null_mut();
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(pointer, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Capped = Capped;

#[test]
fn fix_a_file_with_huge_numbers_opens_and_draws() {
    for (kind, size) in [
        ("ellipse", "1e300"),
        ("rectangle", "1e12"),
        ("ellipse", "1e12"),
        ("diamond", "1e9"),
    ] {
        let file = format!(
            r##"{{"type":"excalidraw","elements":[{{"id":"r","type":"{kind}","x":0,"y":0,"width":{size},"height":{size},"fillStyle":"hachure","backgroundColor":"#ffc9c9","strokeColor":"#1e1e1e","seed":1}}]}}"##
        );
        let board = Board::from_file(&file).expect("opens");
        for element in &board.elements {
            let _ = generate_element_shape(element);
        }
    }
}
