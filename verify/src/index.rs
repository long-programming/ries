//! Paged ordered index and address-stable storage for native-precision expressions.
use crate::stack::Raw;
use std::{
    cmp::Ordering,
    ffi::c_void,
    mem::size_of,
    ops::{Index, IndexMut},
    ptr,
};

pub(super) type Expr = *mut c_void;
type Id = u32;
const NONE: Id = Id::MAX;
const WIDTH: usize = 32;
pub(super) const NEAR: usize = 2;
const CHUNK: usize = 64;
// Each non-root branch has at least WIDTH/2 children. A deeper
// tree would require more leaves than we can address with Id.
const LEVELS: usize = (Id::BITS / (WIDTH / 2).ilog2()) as usize;
type Path = [(Id, usize); LEVELS];

#[cfg(feature = "bench-index")]
#[path = "../../harness/lookup.rs"]
mod lookup;

#[derive(Clone, Copy)]
struct Slot {
    hint: f32,
    expr: Expr,
}
#[repr(C)]
struct Page {
    len: usize,
    hints: [f32; WIDTH],
    children: [Id; WIDTH + 1],
    prev: Id,
    exprs: [Expr; WIDTH],
    next: Id,
}

impl Page {
    fn insert(&mut self, pos: usize, value: Slot) {
        self.hints.copy_within(pos..self.len, pos + 1);
        self.exprs.copy_within(pos..self.len, pos + 1);
        self.hints[pos] = value.hint;
        self.exprs[pos] = value.expr;
        self.len += 1;
    }

    fn empty() -> Self {
        Self {
            hints: [f32::INFINITY; WIDTH],
            exprs: [ptr::null_mut(); WIDTH],
            len: 0,
            children: [NONE; WIDTH + 1],
            prev: NONE,
            next: NONE,
        }
    }
}

// Bounded increments avoid reallocating the entire index during a search.
// Page IDs stay valid when the outer directory grows.
struct Pages {
    blocks: Vec<Vec<Page>>,
    len: usize,
    reserved: usize,
}

impl Pages {
    fn new() -> Self {
        Self {
            blocks: Vec::new(),
            len: 0,
            reserved: 0,
        }
    }

    fn push(&mut self, remaining: &mut Option<usize>) -> Option<Id> {
        let id = Id::try_from(self.len).ok().filter(|&i| i != NONE)?;
        if self.blocks.last().is_none_or(|b| b.len() == CHUNK) {
            let cap = self.blocks.capacity();
            let extra = if self.blocks.len() == cap {
                cap.max(4)
            } else {
                0
            };
            let growth = extra * size_of::<Vec<Page>>() + CHUNK * size_of::<Page>();
            *remaining = remaining.as_ref()?.checked_sub(growth);
            (*remaining)?;
            let mut block = Vec::new();
            block.try_reserve_exact(CHUNK).ok()?;
            self.blocks.try_reserve_exact(extra).ok()?;
            self.reserved += growth;
            self.blocks.push(block);
        }
        self.blocks.last_mut()?.push(Page::empty());
        self.len += 1;
        Some(id)
    }
}

impl Index<Id> for Pages {
    type Output = Page;
    fn index(&self, id: Id) -> &Page {
        &self.blocks[id as usize / CHUNK][id as usize % CHUNK]
    }
}
impl IndexMut<Id> for Pages {
    fn index_mut(&mut self, id: Id) -> &mut Page {
        &mut self.blocks[id as usize / CHUNK][id as usize % CHUNK]
    }
}

// A block starts with a link to its predecessor, followed by aligned native
// records. Only unique values consume a slot, and records never move.
struct Arena {
    block: *mut u8,
    offset: usize,
    stride: usize,
    alignment: usize,
    bytes: usize,
    reserved: usize,
}

impl Arena {
    unsafe fn reserve(&mut self, used: usize, budget: &mut Option<usize>) -> Option<Expr> {
        if used == 0 || used > self.stride {
            return None;
        }
        let size = used.next_multiple_of(self.alignment);
        if self.offset > self.bytes - size {
            *budget = budget.as_ref()?.checked_sub(self.bytes);
            (*budget)?;
            let block = libc::malloc(self.bytes).cast::<u8>();
            if block.is_null() {
                return None;
            }
            block.cast::<*mut u8>().write(self.block);
            self.block = block;
            self.offset = size_of::<Expr>().next_multiple_of(self.alignment);
            self.reserved += self.bytes;
        }
        let dst = self.block.add(self.offset);
        self.offset += size;
        Some(dst.cast())
    }
}

impl Drop for Arena {
    fn drop(&mut self) {
        while !self.block.is_null() {
            unsafe {
                let prev = self.block.cast::<*mut u8>().read();
                libc::free(self.block.cast());
                self.block = prev;
            }
        }
    }
}

pub struct ExprIndex {
    #[cfg(feature = "bench-index")]
    pub(super) timings: lookup::Timings,
    arena: Arena,
    pages: Pages,
    root: Id,
    depth: u32,
    pub(super) value_bytes: usize,
    remaining: Option<usize>,
}

pub(super) struct Neighbors {
    pub near: [Expr; NEAR * 2],
    pub stored: Expr,
    pub reserved: usize,
}

impl ExprIndex {
    fn page(&mut self) -> Option<Id> {
        self.pages.push(&mut self.remaining)
    }

    // Only split on a new key in a full leaf. If its parent also needs
    // space, the promoted separator moves the later children to its right.
    fn split(&mut self, left: Id, path: &[(Id, usize)]) -> Option<Id> {
        let mid = WIDTH / 2;
        let (parent, pos) = if let Some((&(parent, pos), rest)) = path.split_last() {
            if self.pages[parent].len == WIDTH {
                let right = self.split(parent, rest)?;
                if pos > mid {
                    (right, pos - mid - 1)
                } else {
                    (parent, pos)
                }
            } else {
                (parent, pos)
            }
        } else {
            let root = self.page()?;
            self.pages[root].children[0] = left;
            (root, 0)
        };
        let internal = self.pages[left].children[0] != NONE;
        let Some(right) = self.page() else {
            if path.is_empty() {
                self.pages.blocks.last_mut()?.pop();
                self.pages.len -= 1;
            }
            return None;
        };
        if path.is_empty() {
            self.root = parent;
            self.depth += 1;
        }
        let first = mid + usize::from(internal);
        let count = WIDTH - first;
        let sep = Slot {
            hint: self.pages[left].hints[mid],
            expr: self.pages[left].exprs[mid],
        };
        for i in 0..count {
            self.pages[right].hints[i] = self.pages[left].hints[first + i];
            self.pages[right].exprs[i] = self.pages[left].exprs[first + i];
        }
        self.pages[right].len = count;
        self.pages[left].len = mid;
        self.pages[left].hints[mid..].fill(f32::INFINITY);
        if !internal {
            let next = self.pages[left].next;
            self.pages[right].prev = left;
            self.pages[right].next = next;
            self.pages[left].next = right;
            if next != NONE {
                self.pages[next].prev = right;
            }
        } else {
            for i in 0..=count {
                self.pages[right].children[i] = self.pages[left].children[first + i];
            }
        }
        let p = &mut self.pages[parent];
        p.children.copy_within(pos + 1..p.len + 1, pos + 2);
        p.children[pos + 1] = right;
        p.insert(pos, sep);
        Some(right)
    }

    fn adjacent(&self, page: Id, pos: usize, out: &mut [Expr; NEAR * 2]) {
        let mut left = page;
        let mut slot = pos;
        for p in &mut out[..NEAR] {
            if slot == 0 {
                left = self.pages[left].prev;
                if left == NONE {
                    break;
                }
                slot = self.pages[left].len;
            }
            slot -= 1;
            *p = self.pages[left].exprs[slot];
        }
        let mut right = page;
        let mut slot = pos;
        for p in &mut out[NEAR..] {
            if slot == self.pages[right].len {
                right = self.pages[right].next;
                if right == NONE {
                    break;
                }
                slot = 0;
            }
            *p = self.pages[right].exprs[slot];
            slot += 1;
        }
    }

    #[inline]
    fn locate(
        &self,
        hint: f32,
        path: &mut Path,
        compare: impl Fn(Expr) -> Ordering,
    ) -> Result<Expr, (Id, usize)> {
        let mut depth = 0;
        let mut id = self.root;
        loop {
            let p = &self.pages[id];
            // Count strictly smaller projections across a fixed, vectorizable
            // span. Infinity padding never counts, even for overflowing hints.
            // Compare ties in native precision, including signed zeros.
            let mut pos = p.hints.iter().map(|&s| u32::from(s < hint)).sum::<u32>() as usize;
            while pos < p.len && p.hints[pos] == hint {
                match compare(p.exprs[pos]) {
                    Ordering::Less => pos += 1,
                    Ordering::Greater => break,
                    Ordering::Equal => return Ok(p.exprs[pos]),
                }
            }
            if p.children[0] != NONE {
                path[depth] = (id, pos);
                depth += 1;
                id = p.children[pos];
                continue;
            }
            return Err((id, pos));
        }
    }

    unsafe fn insert(
        &mut self,
        hint: f32,
        write: impl FnOnce(Expr),
        used: usize,
        out: &mut Neighbors,
        compare: impl Fn(Expr) -> Ordering,
    ) -> Option<i32> {
        if self.root == NONE {
            self.root = self.page()?;
            self.depth = 1;
        }
        let mut path = [(NONE, 0); LEVELS];
        #[cfg(feature = "bench-index")]
        let start = std::time::Instant::now();
        let found = self.locate(hint, &mut path, compare);
        #[cfg(feature = "bench-index")]
        self.timings.record(start.elapsed(), found.is_ok());
        let (mut id, mut pos) = match found {
            Ok(expr) => {
                out.near[0] = expr;
                return Some(0);
            }
            Err(place) => place,
        };
        if self.pages[id].len == WIDTH {
            let right = self.split(id, &path[..self.depth as usize - 1])?;
            if pos > WIDTH / 2 {
                id = right;
                pos -= WIDTH / 2;
            }
        }
        let expr = self.arena.reserve(used, &mut self.remaining)?;
        write(expr);
        out.stored = expr;
        self.adjacent(id, pos, &mut out.near);
        self.pages[id].insert(pos, Slot { expr, hint });
        Some(1)
    }
}

// Retain the native value, a binary64 slope, then NUL-terminated symbols.
// The maximum stride bounds one allocation. Shorter records only need
// padding up to the next native alignment boundary.
fn layout(value_bytes: usize, max_len: usize) -> (usize, usize) {
    let alignment = (1usize << value_bytes.trailing_zeros()).max(align_of::<f64>());
    let stride = (value_bytes + size_of::<f64>() + max_len + 1).next_multiple_of(alignment);
    (stride, alignment)
}

/// # Safety
/// value_bytes describes the native precision. bytes must be writable.
pub unsafe fn ries_index_new(
    value_bytes: usize,
    max_len: usize,
    block_bytes: usize,
    limit: usize,
    bytes: *mut usize,
) -> *mut ExprIndex {
    // Raw holds at most 16 bytes, and expression lengths use signed 16-bit
    // offsets. Validate both before computing the aligned allocation size.
    if !(size_of::<f64>()..=size_of::<Raw>()).contains(&value_bytes)
        || max_len > i16::MAX as usize
        || block_bytes > isize::MAX as usize
    {
        bytes.write(0);
        return ptr::null_mut();
    }
    let (stride, alignment) = layout(value_bytes, max_len);
    allocate(value_bytes, stride, alignment, block_bytes, limit, bytes)
}

unsafe fn allocate(
    value_bytes: usize,
    stride: usize,
    alignment: usize,
    block_bytes: usize,
    limit: usize,
    bytes: *mut usize,
) -> *mut ExprIndex {
    bytes.write(size_of::<ExprIndex>());
    if limit < size_of::<ExprIndex>() {
        return ptr::null_mut();
    }
    let header = size_of::<Expr>().next_multiple_of(alignment);
    let block_bytes = block_bytes.max(header + stride);
    Box::into_raw(Box::new(ExprIndex {
        arena: Arena {
            block: ptr::null_mut(),
            offset: block_bytes,
            stride,
            alignment,
            bytes: block_bytes,
            reserved: 0,
        },
        #[cfg(feature = "bench-index")]
        timings: lookup::Timings::default(),
        pages: Pages::new(),
        root: NONE,
        depth: 0,
        value_bytes,
        remaining: Some(usize::MAX),
    }))
}

impl ExprIndex {
    pub(super) fn reserved(&self) -> usize {
        size_of::<Self>() + self.pages.reserved + self.arena.reserved
    }

    // Compare against the candidate in place. Only a unique key needs
    // storage. Its writer must initialize the record within `used` bytes.
    pub(super) unsafe fn probe(
        &mut self,
        hint: f64,
        write: impl FnOnce(Expr),
        used: usize,
        available: usize,
        compare: impl Fn(Expr) -> Ordering,
    ) -> (i32, Neighbors) {
        let mut result = Neighbors {
            near: [ptr::null_mut(); NEAR * 2],
            stored: ptr::null_mut(),
            reserved: 0,
        };
        self.remaining = Some(available);
        let status = self.insert(hint as f32, write, used, &mut result, compare);
        result.reserved = self.reserved();
        (
            status.unwrap_or(if self.remaining.is_none() { -2 } else { -1 }),
            result,
        )
    }
}

/// # Safety
/// index is live. visit may inspect, but must not mutate, the native expressions or index.
pub unsafe fn ries_index_visit(
    index: *const ExprIndex,
    visit: Option<impl FnMut(Raw, f64, &std::ffi::CStr, usize)>,
) -> u32 {
    let index = &*index;
    if let Some(mut visit) = visit {
        // The original root leaf remains the leftmost leaf across all splits.
        if index.root != NONE {
            let mut id = 0;
            let mut n = 0;
            while id != NONE {
                let p = &index.pages[id];
                for &expr in &p.exprs[..p.len] {
                    let v = expr.cast::<Raw>().read_unaligned();
                    let dx = expr.byte_add(index.value_bytes).cast::<f64>();
                    visit(
                        v,
                        dx.read_unaligned(),
                        std::ffi::CStr::from_ptr(dx.add(1).cast()),
                        n,
                    );
                    n += 1;
                }
                id = p.next;
            }
        }
    }
    index.depth
}

/// # Safety
/// Pass the pointer from ries_index_new exactly once.
pub unsafe fn ries_index_free(index: *mut ExprIndex) {
    #[cfg(feature = "bench-index")]
    (*index).replay();
    drop(Box::from_raw(index));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn probe(index: &mut ExprIndex, key: i32, hint: f64, budget: usize) -> (i32, Neighbors) {
        unsafe {
            index.probe(
                hint,
                |p| p.cast::<i32>().write(key),
                size_of::<i32>(),
                budget,
                |p| (*p.cast::<i32>()).cmp(&key),
            )
        }
    }

    #[test]
    fn duplicate_in_full_root_needs_no_split_or_budget() {
        let mut index = unsafe { Box::from_raw(allocate(4, 4, 4, 1024, usize::MAX, &mut 0)) };
        for key in 0..WIDTH as i32 {
            assert_eq!(probe(&mut index, key, f64::from(key), usize::MAX).0, 1);
        }
        let reserved = index.reserved();
        let (status, duplicate) = probe(&mut index, 0, 0.0, 0);
        assert_eq!(status, 0);
        assert_eq!(index.depth, 1);
        assert_eq!(duplicate.reserved, reserved);
    }

    #[test]
    fn short_records_share_blocks_without_overlapping() {
        for (width, size, used) in [(8, 64, 19), (16, 80, 31)] {
            unsafe {
                let mut index = Box::from_raw(ries_index_new(width, 21, size, usize::MAX, &mut 0));
                let mut budget = Some(size);
                let first = index.arena.reserve(used, &mut budget).unwrap().cast::<u8>();
                first.write_bytes(1, used);
                let second = index.arena.reserve(used, &mut budget).unwrap().cast::<u8>();
                second.write_bytes(2, used);
                assert_eq!(second.addr() % width, 0);
                assert_eq!(first.add(used - 1).read(), 1);
                assert_eq!(budget, Some(0));
                assert!(index.arena.reserve(used, &mut budget).is_none());
            }
        }
    }

    #[test]
    fn precision_specific_records_include_terminator_and_padding() {
        assert_eq!(layout(8, 21), (40, 8));
        assert_eq!(layout(16, 21), (48, 16));
        assert_eq!(layout(16, 24), (64, 16));
    }

    #[test]
    fn rejects_invalid_layouts_and_oversized_records_before_copying() {
        unsafe {
            for (width, len) in [(0, 21), (7, 21), (17, 21), (8, usize::MAX)] {
                assert!(ries_index_new(width, len, 64, usize::MAX, &mut 0).is_null());
            }
            let mut index = Box::from_raw(ries_index_new(8, 7, 64, usize::MAX, &mut 0));
            let mut budget = Some(64);
            assert!(index.arena.reserve(25, &mut budget).is_none());
            assert_eq!(budget, Some(64));
            assert!(index.arena.reserve(24, &mut budget).is_some());
            assert_eq!(budget, Some(0));
        }
    }

    #[test]
    fn full_arena_accepts_duplicates_and_retries_after_a_budget_stop() {
        // Each block fits one aligned record. No additional page is needed.
        let mut index = unsafe { Box::from_raw(allocate(4, 16, 16, 32, usize::MAX, &mut 0)) };
        let mut insert = |key, budget| probe(&mut index, key, 0.0, budget);
        let (status, first) = insert(1, usize::MAX);
        assert_eq!(status, 1);
        assert_eq!(first.stored.addr() % 16, 0);
        let (status, duplicate) = insert(1, 0);
        assert_eq!(status, 0);
        assert_eq!(duplicate.near[0], first.stored);
        assert_eq!(duplicate.reserved, first.reserved);
        let (status, failed) = insert(2, 31);
        assert_eq!(status, -2);
        assert_eq!(failed.reserved, first.reserved);
        let (status, second) = insert(2, 32);
        assert_eq!(status, 1);
        assert_eq!(second.near[0], first.stored);
        assert_eq!(second.reserved, first.reserved + 32);
    }

    #[test]
    fn neighborhoods_and_duplicates_across_splits() {
        // Force many native values to share a hint, including across leaf and
        // internal separators. Compare every answer with a fully ordered map.
        let values: Vec<i32> = (-4096..4096).collect();
        let mut map = BTreeMap::new();
        let mut index = unsafe {
            Box::from_raw(allocate(
                4,
                size_of::<i32>(),
                align_of::<i32>(),
                128,
                usize::MAX,
                &mut 0,
            ))
        };
        for i in 0..values.len() * 2 {
            let value = &values[(i * 4051) % 8192];
            let key = *value;
            // Exercise overflow, underflow and rounding to the same f32.
            let hint = match key.abs() {
                0..=1023 => f64::from(key) * 1e-200,
                1024..=2047 => f64::from(key.signum()) + f64::from(key) * 1e-12,
                2048..=3071 => f64::from(key / 64),
                _ => f64::from(key) * 1e200,
            };
            let (inserted, Neighbors { near, stored, .. }) =
                probe(&mut index, key, hint, usize::MAX);
            if map.contains_key(&key) {
                assert_eq!(inserted, 0);
                assert_eq!(near[0], map[&key]);
            } else {
                let mut expected = [ptr::null_mut(); NEAR * 2];
                for (slot, (_, &p)) in expected[..NEAR].iter_mut().zip(map.range(..key).rev()) {
                    *slot = p;
                }
                for (slot, (_, &p)) in expected[NEAR..].iter_mut().zip(map.range(key..)) {
                    *slot = p;
                }
                assert_eq!(inserted, 1);
                assert_eq!(near, expected);
                assert_eq!(unsafe { *stored.cast::<i32>() }, key);
                map.insert(key, stored);
            }
        }
        assert!(index.depth >= 3);
    }
}
