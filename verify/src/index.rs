//! Paged ordered index and address-stable storage for native-precision expressions.
use std::{
    cmp::Ordering,
    ffi::c_void,
    mem::size_of,
    ops::{Index, IndexMut},
    ptr,
};

type Expr = *mut c_void;
type Compare = unsafe extern "C" fn(Expr, Expr) -> i32;
type Id = u32;
const NONE: Id = Id::MAX;
const WIDTH: usize = 32;
const NEAR: usize = 2;
const CHUNK: usize = 64;

#[derive(Clone, Copy)]
struct Slot {
    hint: f64,
    expr: Expr,
}
const EMPTY: Slot = Slot {
    hint: 0.0,
    expr: ptr::null_mut(),
};

struct Page {
    slots: [Slot; WIDTH],
    len: usize,
    children: Id,
    prev: Id,
    next: Id,
}

impl Page {
    fn empty() -> Self {
        Self {
            slots: [EMPTY; WIDTH],
            len: 0,
            children: NONE,
            prev: NONE,
            next: NONE,
        }
    }
}

// Bounded increments avoid reallocating the entire index during a search.
// Page IDs stay valid when the outer directory grows.
struct Pool<T> {
    blocks: Vec<Vec<T>>,
    len: usize,
    reserved: usize,
}

impl<T> Pool<T> {
    fn new() -> Self {
        Self {
            blocks: Vec::new(),
            len: 0,
            reserved: 0,
        }
    }

    fn push(&mut self, value: T, remaining: &mut Option<usize>) -> Option<Id> {
        let id = Id::try_from(self.len).ok().filter(|&i| i != NONE)?;
        if self.blocks.last().is_none_or(|b| b.len() == CHUNK) {
            let cap = self.blocks.capacity();
            let extra = if self.blocks.len() == cap {
                cap.max(4)
            } else {
                0
            };
            let growth = extra * size_of::<Vec<T>>() + CHUNK * size_of::<T>();
            *remaining = remaining.as_ref()?.checked_sub(growth);
            (*remaining)?;
            let mut block = Vec::new();
            block.try_reserve_exact(CHUNK).ok()?;
            self.blocks.try_reserve_exact(extra).ok()?;
            self.reserved += growth;
            self.blocks.push(block);
        }
        self.blocks.last_mut()?.push(value);
        self.len += 1;
        Some(id)
    }
}

impl<T> Index<Id> for Pool<T> {
    type Output = T;
    fn index(&self, id: Id) -> &T {
        &self.blocks[id as usize / CHUNK][id as usize % CHUNK]
    }
}
impl<T> IndexMut<Id> for Pool<T> {
    fn index_mut(&mut self, id: Id) -> &mut T {
        &mut self.blocks[id as usize / CHUNK][id as usize % CHUNK]
    }
}

// A block starts with a link to its predecessor, followed by aligned native
// records. Only unique values consume a slot, and records never move.
struct Arena {
    block: *mut u8,
    offset: usize,
    stride: usize,
    header: usize,
    bytes: usize,
    reserved: usize,
}

impl Arena {
    unsafe fn store(&mut self, src: Expr, used: usize, budget: &mut Option<usize>) -> Option<Expr> {
        if self.offset > self.bytes - self.stride {
            *budget = budget.as_ref()?.checked_sub(self.bytes);
            (*budget)?;
            let block = libc::malloc(self.bytes).cast::<u8>();
            if block.is_null() {
                return None;
            }
            block.cast::<*mut u8>().write(self.block);
            self.block = block;
            self.offset = self.header;
            self.reserved += self.bytes;
        }
        let dst = self.block.add(self.offset);
        ptr::copy_nonoverlapping(src.cast::<u8>(), dst, used);
        self.offset += self.stride;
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
    arena: Arena,
    pages: Pool<Page>,
    children: Pool<[Id; WIDTH + 1]>,
    root: Id,
    depth: u32,
    compare: Compare,
    remaining: Option<usize>,
}

#[repr(C)]
pub struct Neighbors {
    near: [Expr; NEAR * 2],
    stored: Expr,
    reserved: usize,
}

impl ExprIndex {
    fn page(&mut self, internal: bool) -> Option<Id> {
        let mut page = Page::empty();
        if internal {
            page.children = self.children.push([NONE; WIDTH + 1], &mut self.remaining)?;
        }
        self.pages.push(page, &mut self.remaining)
    }

    // Split a full child underneath a non-full parent. Leaf separators are
    // borrowed from the first value in the right page; internal ones move up.
    fn split(&mut self, parent: Id, pos: usize, left: Id) -> Option<()> {
        let mid = WIDTH / 2;
        let lc = self.pages[left].children;
        let right = self.page(lc != NONE)?;
        let first = mid + usize::from(lc != NONE);
        let count = WIDTH - first;
        let sep = self.pages[left].slots[mid];
        for i in 0..count {
            self.pages[right].slots[i] = self.pages[left].slots[first + i];
        }
        self.pages[right].len = count;
        self.pages[left].len = mid;
        if lc == NONE {
            let next = self.pages[left].next;
            self.pages[right].prev = left;
            self.pages[right].next = next;
            self.pages[left].next = right;
            if next != NONE {
                self.pages[next].prev = right;
            }
        } else {
            let rc = self.pages[right].children;
            for i in 0..=count {
                self.children[rc][i] = self.children[lc][first + i];
            }
        }
        let p = &mut self.pages[parent];
        self.children[p.children].copy_within(pos + 1..p.len + 1, pos + 2);
        self.children[p.children][pos + 1] = right;
        p.slots.copy_within(pos..p.len, pos + 1);
        p.slots[pos] = sep;
        p.len += 1;
        Some(())
    }

    fn cmp(&self, a: Slot, b: Slot) -> Ordering {
        if a.hint < b.hint {
            Ordering::Less
        } else if a.hint > b.hint {
            Ordering::Greater
        } else {
            // SAFETY: Both the retained record and the current candidate are live.
            unsafe { (self.compare)(a.expr, b.expr) }.cmp(&0)
        }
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
            *p = self.pages[left].slots[slot].expr;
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
            *p = self.pages[right].slots[slot].expr;
            slot += 1;
        }
    }

    unsafe fn insert(&mut self, mut value: Slot, used: usize, out: &mut Neighbors) -> Option<i32> {
        if self.root == NONE {
            self.root = self.page(false)?;
            self.depth = 1;
        } else if self.pages[self.root].len == WIDTH {
            let root = self.page(true)?;
            self.children[self.pages[root].children][0] = self.root;
            self.split(root, 0, self.root)?;
            self.root = root;
            self.depth += 1;
        }
        let mut id = self.root;
        loop {
            let p = &self.pages[id];
            let pos = match p.slots[..p.len].binary_search_by(|&s| self.cmp(s, value)) {
                Ok(i) => {
                    out.near[0] = p.slots[i].expr;
                    return Some(0);
                }
                Err(i) => i,
            };
            if p.children == NONE {
                value.expr = self.arena.store(value.expr, used, &mut self.remaining)?;
                out.stored = value.expr;
                self.adjacent(id, pos, &mut out.near);
                let p = &mut self.pages[id];
                p.slots.copy_within(pos..p.len, pos + 1);
                p.slots[pos] = value;
                p.len += 1;
                return Some(1);
            }
            let child = self.children[p.children][pos];
            if self.pages[child].len == WIDTH {
                self.split(id, pos, child)?;
                match self.cmp(value, self.pages[id].slots[pos]) {
                    Ordering::Greater => {
                        id = self.children[self.pages[id].children][pos + 1];
                    }
                    Ordering::Equal => {
                        out.near[0] = self.pages[id].slots[pos].expr;
                        return Some(0);
                    }
                    Ordering::Less => id = child,
                }
            } else {
                id = child;
            }
        }
    }
}

/// # Safety
/// bytes is writable. stride and alignment describe a nonempty native record
/// supported by malloc. The comparator orders live native records.
#[no_mangle]
pub unsafe extern "C" fn ries_index_new(
    compare: Compare,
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
            header,
            bytes: block_bytes,
            reserved: 0,
        },
        pages: Pool::new(),
        children: Pool::new(),
        root: NONE,
        depth: 0,
        compare,
        remaining: Some(usize::MAX),
    }))
}

/// # Safety
/// The index is exclusively borrowed. expr has at least used bytes (at most
/// the configured stride), containing the key and the complete expression.
/// out points to writable storage. The native comparator imposes numeric order.
#[no_mangle]
pub unsafe extern "C" fn ries_index_insert(
    index: *mut ExprIndex,
    hint: f64,
    expr: Expr,
    used: usize,
    available: usize,
    out: *mut Neighbors,
) -> i32 {
    let index = &mut *index;
    let mut result = Neighbors {
        near: [ptr::null_mut(); NEAR * 2],
        stored: ptr::null_mut(),
        reserved: 0,
    };
    index.remaining = Some(available);
    let status = index.insert(Slot { hint, expr }, used, &mut result);
    result.reserved = size_of::<ExprIndex>()
        + index.pages.reserved
        + index.children.reserved
        + index.arena.reserved;
    out.write(result);
    status.unwrap_or(if index.remaining.is_none() { -2 } else { -1 })
}

/// # Safety
/// index is live. visit may inspect, but must not mutate, the native expressions or index.
#[no_mangle]
pub unsafe extern "C" fn ries_index_visit(
    index: *const ExprIndex,
    visit: Option<unsafe extern "C" fn(Expr, usize)>,
) -> u32 {
    let index = &*index;
    if let Some(visit) = visit {
        // The original root leaf remains the leftmost leaf across all splits.
        if index.root != NONE {
            let mut id = 0;
            let mut n = 0;
            while id != NONE {
                let p = &index.pages[id];
                for s in &p.slots[..p.len] {
                    visit(s.expr, n);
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
#[no_mangle]
pub unsafe extern "C" fn ries_index_free(index: *mut ExprIndex) {
    drop(Box::from_raw(index));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    unsafe extern "C" fn compare(a: Expr, b: Expr) -> i32 {
        (*a.cast::<i32>()).cmp(&*b.cast::<i32>()) as i32
    }

    #[test]
    fn full_arena_accepts_duplicates_and_retries_after_a_budget_stop() {
        // Each block fits one aligned record. No additional page is needed.
        let mut index =
            unsafe { Box::from_raw(ries_index_new(compare, 16, 16, 32, usize::MAX, &mut 0)) };
        let mut insert = |mut key: i32, budget| unsafe {
            let mut result = std::mem::MaybeUninit::uninit();
            let status = ries_index_insert(
                &mut *index,
                0.0,
                ptr::from_mut(&mut key).cast(),
                size_of::<i32>(),
                budget,
                result.as_mut_ptr(),
            );
            (status, result.assume_init())
        };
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
            Box::from_raw(ries_index_new(
                compare,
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
            let expr = ptr::from_ref(value).cast_mut().cast();
            let mut result = std::mem::MaybeUninit::uninit();
            let inserted = unsafe {
                ries_index_insert(
                    &mut *index,
                    (key / 64) as f64,
                    expr,
                    size_of::<i32>(),
                    usize::MAX,
                    result.as_mut_ptr(),
                )
            };
            let Neighbors { near, stored, .. } = unsafe { result.assume_init() };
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
