//! Paged ordered index and address-stable storage for native-precision expressions.
use crate::stack::{Operand, Raw};
use std::{
    cmp::Ordering,
    ffi::{c_void, CStr},
    mem::size_of,
    ops::{Index, IndexMut},
    ptr,
};

type Expr = *mut c_void;
type Id = u32;
const NONE: Id = Id::MAX;
const WIDTH: usize = 32;
pub(super) const NEAR: usize = 2;
const CHUNK: usize = 64;

// Monotone bins on each side of zero. Keep ten fraction bits for the
// 16 exponents from -8 through 7 and clamp the tails (including infinities).
// Signed zeros compare equal and must use the same bin.
const BITS: u32 = 10;
const HALF: usize = 16 << BITS;

fn bucket(x: f32) -> usize {
    let n = ((x.abs().to_bits() >> (23 - BITS)).saturating_sub((127 - 8) << BITS) as usize)
        .min(HALF - 1);
    if x < 0. {
        HALF - 1 - n
    } else {
        HALF + n
    }
}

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
    children: Vec<Id>,
    prev: Id,
    exprs: [Expr; WIDTH],
    next: Id,
    parent: Id,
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
            children: Vec::new(),
            prev: NONE,
            next: NONE,
            parent: NONE,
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

    fn push(&mut self, branch: bool, remaining: &mut Option<usize>) -> Option<Id> {
        let id = Id::try_from(self.len).ok().filter(|&i| i != NONE)?;
        // Only internal pages need a child directory.
        let mut page = Page::empty();
        if branch {
            let bytes = (WIDTH + 1) * size_of::<Id>();
            *remaining = remaining.as_ref()?.checked_sub(bytes);
            (*remaining)?;
            page.children.try_reserve_exact(WIDTH + 1).ok()?;
            page.children.resize(WIDTH + 1, NONE);
        }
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
        self.reserved += page.children.len() * size_of::<Id>();
        self.blocks.last_mut()?.push(page);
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

// A block starts with a link to its predecessor, followed by packed native
// records. Only unique values consume a slot, and records never move.
struct Arena {
    block: *mut u8,
    offset: usize,
    stride: usize,
    bytes: usize,
    reserved: usize,
}

impl Arena {
    unsafe fn reserve(&mut self, used: usize, budget: &mut Option<usize>) -> Option<Expr> {
        if used == 0 || used > self.stride {
            return None;
        }
        if self.offset > self.bytes - used {
            *budget = budget.as_ref()?.checked_sub(self.bytes);
            (*budget)?;
            let block = libc::malloc(self.bytes).cast::<u8>();
            if block.is_null() {
                return None;
            }
            block.cast::<*mut u8>().write(self.block);
            self.block = block;
            self.offset = size_of::<Expr>();
            self.reserved += self.bytes;
        }
        let dst = self.block.add(self.offset);
        self.offset += used;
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
    routes: Box<[Id]>,
    unrestricted: bool,
    depth: u8,
    pub(super) value_bytes: usize,
}

// Only the index can create these views. Each one borrows the arena that
// owns its packed value, binary64 slope and NUL-terminated symbol sequence.
#[derive(Clone, Copy)]
pub(super) struct Record<'a> {
    index: &'a ExprIndex,
    ptr: Expr,
}

impl Record<'_> {
    pub fn value(self) -> Raw {
        // Even the shortest binary64 record holds 16 bytes including its slope.
        unsafe { self.ptr.cast::<Raw>().read_unaligned() }
    }
    pub fn slope(self) -> f64 {
        unsafe {
            self.ptr
                .byte_add(self.index.value_bytes)
                .cast::<f64>()
                .read_unaligned()
        }
    }
    pub fn symbols(&self) -> &CStr {
        let offset = self.index.value_bytes + size_of::<f64>();
        unsafe { CStr::from_ptr(self.ptr.byte_add(offset).cast()) }
    }
}

// Only numeric separators and leaf IDs cross the thread boundary. The
// coordinator owns all pages and all packed records throughout the pass.
#[derive(Clone, Copy)]
pub(crate) struct Route(Id, Id);
impl Route {
    pub const ROOT: Self = Self(NONE, NONE);
}

#[derive(Default)]
pub(crate) struct Directory {
    leaves: Vec<(f32, Id)>,
    bins: Vec<Id>,
}

impl Directory {
    pub fn route(&self, hint: impl FnOnce() -> f32) -> Route {
        if self.bins.is_empty() {
            return Route::ROOT;
        }
        let hint = hint();
        let b = bucket(hint);
        let start = self.bins[b] as usize;
        let range = &self.leaves[start..self.bins[b + 1] as usize];
        let i = start + range.partition_point(|&(bound, _)| bound < hint);
        let (bound, id) = self.leaves[i];
        // A rounded tie with a separator requires native comparison.
        if bound == hint || hint.is_nan() {
            return Route::ROOT;
        }
        Route(id, self.leaves.get(i + 1).map_or(NONE, |&(_, next)| next))
    }
}

struct Neighbors {
    pub near: [Expr; NEAR * 2],
    pub stored: Expr,
    pub reserved: usize,
}

impl ExprIndex {
    pub(crate) fn directory(&self, workers: usize) -> Directory {
        let mut dir = Directory::default();
        // With few generators a small directory costs more to build and
        // query than it saves the coordinator. Defer until larger passes.
        let minimum = if workers == 1 { 8192 } else { 4096 };
        if !self.unrestricted || self.pages.len < minimum {
            return dir;
        }
        fn visit(pages: &Pages, id: Id, upper: f32, depth: u8, leaves: &mut Vec<(f32, Id)>) {
            let p = &pages[id];
            for (i, &child) in p.children[..=p.len].iter().enumerate() {
                let bound = if i == p.len { upper } else { p.hints[i] };
                if depth == 2 {
                    leaves.push((bound, child));
                } else {
                    visit(pages, child, bound, depth - 1, leaves);
                }
            }
        }
        if dir.leaves.try_reserve_exact(self.pages.len).is_err()
            || dir.bins.try_reserve_exact(2 * HALF + 1).is_err()
        {
            return Directory::default();
        }
        visit(
            &self.pages,
            self.root,
            f32::INFINITY,
            self.depth,
            &mut dir.leaves,
        );
        for (i, &(hint, _)) in dir.leaves.iter().enumerate() {
            dir.bins.resize(bucket(hint) + 1, i as Id);
        }
        dir.bins.push(dir.leaves.len() as Id);
        dir
    }

    // Find the parent slot only when splitting. Splitting an ancestor
    // can move this page to a different parent, so read the link again.
    fn split(&mut self, left: Id, remaining: &mut Option<usize>) -> Option<Id> {
        let mid = WIDTH / 2;
        let mut parent = self.pages[left].parent;
        let root = parent == NONE;
        let pos = if root {
            parent = self.pages.push(true, remaining)?;
            self.pages[parent].children[0] = left;
            0
        } else {
            if self.pages[parent].len == WIDTH {
                self.split(parent, remaining)?;
                parent = self.pages[left].parent;
            }
            let p = &self.pages[parent];
            p.children[..=p.len]
                .iter()
                .position(|&id| id == left)
                .unwrap()
        };
        let internal = !self.pages[left].children.is_empty();
        let Some(right) = self.pages.push(internal, remaining) else {
            if root {
                let unused = self.pages.blocks.last_mut()?.pop()?;
                self.pages.reserved -= unused.children.len() * size_of::<Id>();
                self.pages.len -= 1;
            }
            return None;
        };
        if root {
            self.pages[left].parent = parent;
            self.root = parent;
            self.depth += 1;
        }
        self.pages[right].parent = parent;
        let first = mid + usize::from(internal);
        let count = WIDTH - first;
        let sep = Slot {
            hint: self.pages[left].hints[mid],
            expr: self.pages[left].exprs[mid],
        };
        // When the first leaf parent splits, every bin still names it.
        // Skip this optional directory for budgeted searches.
        let bytes = HALF * 2 * size_of::<Id>();
        if root && self.depth == 3 && self.unrestricted && (*remaining)? >= bytes {
            let mut routes = Vec::new();
            if routes.try_reserve_exact(HALF * 2).is_ok() {
                *remaining = Some((*remaining)? - bytes);
                routes.resize(HALF * 2, left);
                self.routes = routes.into_boxed_slice();
            }
        }
        if !self.routes.is_empty()
            && internal
            && self.pages[self.pages[left].children[0]].children.is_empty()
        {
            // A bin containing a separator must start at the root, even
            // for an exact hit. Only the contiguous bins owned by the
            // left page above the pivot move right. Higher splits leave
            // leaf parent IDs unchanged.
            let pivot = bucket(sep.hint);
            self.routes[pivot] = NONE;
            for slot in &mut self.routes[pivot + 1..] {
                if *slot != left {
                    break;
                }
                *slot = right;
            }
        }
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
                let child = self.pages[left].children[first + i];
                self.pages[right].children[i] = child;
                self.pages[child].parent = right;
            }
        }
        let p = &mut self.pages[parent];
        p.children.copy_within(pos + 1..p.len + 1, pos + 2);
        p.children[pos + 1] = right;
        p.insert(pos, sep);
        Some(right)
    }

    #[inline(always)]
    fn adjacent(&self, page: Id, pos: usize, out: &mut [Expr; NEAR * 2]) {
        // Most neighborhoods fit in one leaf.
        let p = &self.pages[page];
        if pos >= NEAR && pos + NEAR <= p.len {
            out[..NEAR].copy_from_slice(&p.exprs[pos - NEAR..pos]);
            out[..NEAR].reverse();
            out[NEAR..].copy_from_slice(&p.exprs[pos..pos + NEAR]);
            return;
        }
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
        route: Route,
        compare: impl Fn(Expr) -> Ordering,
    ) -> Result<Expr, (Id, usize)> {
        // A leaf can only lose keys by splitting, which permanently changes
        // its successor. A split since the snapshot invalidates this shortcut.
        let mut id = if route.0 != NONE && self.pages[route.0].next == route.1 {
            route.0
        } else {
            self.routes.get(bucket(hint)).copied().unwrap_or(NONE)
        };
        if id == NONE {
            id = self.root;
        }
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
            if !p.children.is_empty() {
                id = p.children[pos];
                continue;
            }
            return Err((id, pos));
        }
    }

    #[inline(always)]
    unsafe fn insert(
        &mut self,
        (hint, route): (f32, Route),
        write: impl FnOnce(Expr),
        used: usize,
        out: &mut Neighbors,
        remaining: &mut Option<usize>,
        compare: impl Fn(Expr) -> Ordering,
    ) -> Option<i32> {
        if self.root == NONE {
            self.root = self.pages.push(false, remaining)?;
            self.depth = 1;
        }
        #[cfg(feature = "bench-index")]
        let start = self.timings.enabled.then(std::time::Instant::now);
        let found = self.locate(hint, route, compare);
        #[cfg(feature = "bench-index")]
        if let Some(start) = start {
            self.timings.record(start.elapsed(), found.is_ok());
        }
        let (mut id, mut pos) = match found {
            Ok(expr) => {
                out.near[0] = expr;
                return Some(0);
            }
            Err(place) => place,
        };
        if self.pages[id].len == WIDTH {
            let right = self.split(id, remaining)?;
            if pos > WIDTH / 2 {
                id = right;
                pos -= WIDTH / 2;
            }
        }
        let expr = self.arena.reserve(used, remaining)?;
        write(expr);
        out.stored = expr;
        self.adjacent(id, pos, &mut out.near);
        self.pages[id].insert(pos, Slot { expr, hint });
        Some(1)
    }
}

impl ExprIndex {
    pub fn new(
        value_bytes: usize,
        max_len: usize,
        block_bytes: usize,
        limit: usize,
    ) -> Option<Self> {
        // Raw holds at most 16 bytes, and expression lengths use signed 16-bit
        // offsets. Validate both before computing the maximum packed record size.
        if !(size_of::<f64>()..=size_of::<Raw>()).contains(&value_bytes)
            || max_len > i16::MAX as usize
            || block_bytes > isize::MAX as usize
        {
            return None;
        }
        let stride = value_bytes + size_of::<f64>() + max_len + 1;
        (limit >= size_of::<Self>())
            .then(|| Self::allocate(value_bytes, stride, block_bytes, limit))
    }

    fn allocate(value_bytes: usize, stride: usize, block_bytes: usize, limit: usize) -> Self {
        let header = size_of::<Expr>();
        let block_bytes = block_bytes.max(header + stride);
        Self {
            arena: Arena {
                block: ptr::null_mut(),
                offset: block_bytes,
                stride,
                bytes: block_bytes,
                reserved: 0,
            },
            #[cfg(feature = "bench-index")]
            timings: lookup::Timings::default(),
            pages: Pages::new(),
            root: NONE,
            routes: Box::default(),
            unrestricted: limit == usize::MAX,
            depth: 0,
            value_bytes,
        }
    }

    pub fn reserved(&self) -> usize {
        size_of::<Self>()
            + self.pages.reserved
            + self.arena.reserved
            + self.routes.len() * size_of::<Id>()
    }

    // Compare against the candidate in place. Only a unique key needs
    // storage. Its writer must initialize the record within `used` bytes.
    #[inline(always)]
    unsafe fn probe(
        &mut self,
        (hint, route): (f64, Route),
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
        let mut remaining = Some(available);
        let status = self.insert(
            (hint as f32, route),
            write,
            used,
            &mut result,
            &mut remaining,
            compare,
        );
        result.reserved = self.reserved();
        (
            status.unwrap_or(if remaining.is_none() { -2 } else { -1 }),
            result,
        )
    }

    #[inline]
    pub(super) fn store(
        &mut self,
        hint: (f64, Route),
        top: &Operand,
        expr: &[u8],
        available: usize,
        compare: impl Fn(Raw) -> Ordering,
    ) -> (i32, usize, [Option<Record<'_>>; NEAR * 2]) {
        let width = self.value_bytes;
        let offset = width + size_of::<f64>();
        let previous = self.reserved();
        if expr.last() != Some(&0) {
            return (-1, 0, [None; NEAR * 2]);
        }
        // probe reserves offset + len bytes before the write. The slope
        // overlaps only unused bytes of Raw. All accesses are unaligned.
        let (status, result) = unsafe {
            self.probe(
                hint,
                |dst| {
                    dst.cast::<Raw>().write_unaligned(top.value);
                    dst.byte_add(width).cast::<f64>().write_unaligned(top.dx);
                    ptr::copy_nonoverlapping(
                        expr.as_ptr(),
                        dst.byte_add(offset).cast(),
                        expr.len(),
                    );
                },
                offset + expr.len(),
                available,
                |a| compare(a.cast::<Raw>().read_unaligned()),
            )
        };
        #[cfg(feature = "bench-index")]
        if self.timings.enabled && status >= 0 {
            self.timings.queries.push(top.value);
        }
        let near = result
            .near
            .map(|ptr| (!ptr.is_null()).then_some(Record { index: self, ptr }));
        (status, result.reserved - previous, near)
    }

    pub fn visit(&self, visit: Option<impl FnMut(Raw, f64, &std::ffi::CStr, usize)>) -> u32 {
        if let Some(mut visit) = visit {
            // The original root leaf remains the leftmost leaf across all splits.
            if self.root != NONE {
                let mut id = 0;
                let mut n = 0;
                while id != NONE {
                    let p = &self.pages[id];
                    for &expr in &p.exprs[..p.len] {
                        let record = Record {
                            index: self,
                            ptr: expr,
                        };
                        visit(record.value(), record.slope(), record.symbols(), n);
                        n += 1;
                    }
                    id = p.next;
                }
            }
        }
        self.depth.into()
    }
}
#[cfg(feature = "bench-index")]
impl Drop for ExprIndex {
    fn drop(&mut self) {
        self.replay();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn probe(index: &mut ExprIndex, key: i32, hint: f64, budget: usize) -> (i32, Neighbors) {
        routed_probe(index, key, hint, budget, Route::ROOT)
    }

    fn routed_probe(
        index: &mut ExprIndex,
        key: i32,
        hint: f64,
        budget: usize,
        route: Route,
    ) -> (i32, Neighbors) {
        unsafe {
            index.probe(
                (hint, route),
                |p| p.cast::<i32>().write(key),
                size_of::<i32>(),
                budget,
                |p| (*p.cast::<i32>()).cmp(&key),
            )
        }
    }

    #[test]
    fn duplicate_in_full_root_needs_no_split_or_budget() {
        let mut index = ExprIndex::allocate(4, 4, 1024, usize::MAX);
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
    fn failed_root_split_preserves_contents_and_budget() {
        let mut index = ExprIndex::allocate(4, 4, 1024, usize::MAX);
        for key in 0..WIDTH as i32 {
            assert_eq!(probe(&mut index, key, f64::from(key), usize::MAX).0, 1);
        }
        let before = index.reserved();
        assert_eq!(probe(&mut index, 100, 100., 0).0, -2);
        assert_eq!(index.reserved(), before);
        assert_eq!(probe(&mut index, 4, 4., 0).0, 0);
        assert_eq!(probe(&mut index, 100, 100., usize::MAX).0, 1);
        assert_eq!(index.depth, 2);
    }

    #[test]
    fn short_records_share_blocks_without_overlapping() {
        for (width, size, used) in [(8, 48, 19), (10, 56, 23), (16, 72, 31)] {
            unsafe {
                let mut index = ExprIndex::new(width, 21, size, usize::MAX).unwrap();
                let mut budget = Some(size);
                let first = index.arena.reserve(used, &mut budget).unwrap().cast::<u8>();
                first.write_bytes(1, used);
                let second = index.arena.reserve(used, &mut budget).unwrap().cast::<u8>();
                second.write_bytes(2, used);
                assert_eq!(second.addr() - first.addr(), used);
                assert_eq!(first.add(used - 1).read(), 1);
                assert_eq!(budget, Some(0));
                assert!(index.arena.reserve(used, &mut budget).is_none());
            }
        }
    }

    #[test]
    fn packed_records_preserve_native_keys_slopes_and_terminators() {
        for double in [true, false] {
            use crate::scalar::{native_precision, Machine, Real};
            let machine = Machine::new(double);
            let width = machine.value_bytes();
            let mut index = ExprIndex::new(width, 21, 128, usize::MAX).unwrap();
            native_precision!(machine, N, {
                for i in 1..100 {
                    let value = N::new(i as f64, &machine);
                    let top = Operand {
                        value: value.pack(),
                        dx: 0.5 * i as f64,
                        tag: 0,
                    };
                    let (status, _, near) =
                        index.store((i as f64, Route::ROOT), &top, b"xq\0", usize::MAX, |raw| {
                            N::load(raw, &machine).partial_cmp(&value).unwrap()
                        });
                    assert_eq!(status, 1);
                    if i > 1 {
                        let prior = near[0].unwrap();
                        assert_eq!(N::load(prior.value(), &machine).double(), (i - 1) as f64);
                        assert_eq!(prior.slope(), 0.5 * (i - 1) as f64);
                        assert_eq!(prior.symbols(), c"xq");
                    }
                }
            });
        }
    }

    #[test]
    fn rejects_invalid_layouts_and_oversized_records_before_copying() {
        unsafe {
            for (width, len) in [(0, 21), (7, 21), (17, 21), (8, usize::MAX)] {
                assert!(ExprIndex::new(width, len, 64, usize::MAX).is_none());
            }
            let mut index = ExprIndex::new(8, 7, 64, usize::MAX).unwrap();
            let mut budget = Some(64);
            assert!(index.arena.reserve(25, &mut budget).is_none());
            assert_eq!(budget, Some(64));
            assert!(index.arena.reserve(24, &mut budget).is_some());
            assert_eq!(budget, Some(0));
        }
    }

    #[test]
    fn full_arena_accepts_duplicates_and_retries_after_a_budget_stop() {
        // Each block fits one test record. No additional page is needed.
        let mut index = ExprIndex::allocate(4, 4, 12, usize::MAX);
        let mut insert = |key, budget| probe(&mut index, key, 0.0, budget);
        let (status, first) = insert(1, usize::MAX);
        assert_eq!(status, 1);
        assert!(!first.stored.is_null());
        let (status, duplicate) = insert(1, 0);
        assert_eq!(status, 0);
        assert_eq!(duplicate.near[0], first.stored);
        assert_eq!(duplicate.reserved, first.reserved);
        let (status, failed) = insert(2, 11);
        assert_eq!(status, -2);
        assert_eq!(failed.reserved, first.reserved);
        let (status, second) = insert(2, 12);
        assert_eq!(status, 1);
        assert_eq!(second.near[0], first.stored);
        assert_eq!(second.reserved, first.reserved + 12);
    }

    #[test]
    fn neighborhoods_and_duplicates_across_splits() {
        // Force many native values to share a hint, including across leaf and
        // internal separators. Compare every answer with a fully ordered map.
        check_map(4096, usize::MAX, |key| match key.abs() {
            0..=1023 => f64::from(key) * 1e-200,
            1024..=2047 => f64::from(key.signum()) + f64::from(key) * 1e-12,
            2048..=3071 => f64::from(key / 64),
            _ => f64::from(key) * 1e200,
        });
    }

    #[test]
    fn routed_and_budgeted_searches_agree_with_ordered_map() {
        for limit in [usize::MAX, 16 << 20] {
            let index = check_map(32768, limit, |key| f64::from(key) / 4096.);
            assert!(index.depth >= 4);
            if limit == usize::MAX {
                assert!(index.routes.contains(&NONE));
                assert!(index.routes.iter().any(|&id| id != NONE));
            } else {
                assert!(index.routes.is_empty());
            }
        }
    }

    #[test]
    fn pass_snapshot_survives_splits_and_rounded_separator_ties() {
        let mut index = ExprIndex::allocate(4, 4, 4096, usize::MAX);
        // Leave two gaps after every existing key, then force leaf splits.
        for i in 0..100000 {
            let key = 3 * i;
            assert_eq!(probe(&mut index, key, key as f64, usize::MAX).0, 1);
        }
        let directory = index.directory(4);
        assert!(!directory.leaves.is_empty());
        for &(bound, _) in &directory.leaves {
            assert_eq!(directory.route(|| bound).0, NONE);
        }
        let mut stale = 0;
        for i in 0..160000 {
            let key = (i * 7919 % 80000) * 3 + 1 + i / 80000;
            let route = directory.route(|| key as f32);
            assert_ne!(route.0, NONE);
            stale += usize::from(index.pages[route.0].next != route.1);
            let (status, r) = routed_probe(&mut index, key, key as f64, usize::MAX, route);
            assert_eq!(status, 1);
            assert_eq!(
                r.near[0],
                probe(&mut index, key - 1, (key - 1) as f64, usize::MAX)
                    .1
                    .near[0]
            );
            let right = key + 2 - i / 80000;
            assert_eq!(
                r.near[NEAR],
                probe(&mut index, right, right as f64, usize::MAX).1.near[0]
            );
            let (status, dup) = routed_probe(&mut index, key, key as f64, usize::MAX, route);
            assert_eq!(status, 0);
            assert_eq!(dup.near[0], r.stored);
        }
        assert!(stale > 0);
    }

    fn check_map(half: i32, limit: usize, project: impl Fn(i32) -> f64) -> ExprIndex {
        let mut map = BTreeMap::new();
        let mut index = ExprIndex::allocate(4, 4, 1024, limit);
        for i in 0..half * 4 {
            let key = (i * 4051) % (half * 2) - half;
            let hint = project(key);
            let available = limit - index.reserved();
            let (inserted, Neighbors { near, stored, .. }) =
                probe(&mut index, key, hint, available);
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
        index
    }
}
