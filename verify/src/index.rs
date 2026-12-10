//! A paged ordered index for native RIES values. Leaves own no expressions:
//! payloads live in the C arena until the search ends. Keys with the same
//! binary64 projection are compared by C at the build's actual precision.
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

pub struct ExprIndex {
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
            // SAFETY: These are native arena pointers kept alive by the caller.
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

    fn insert(&mut self, value: Slot, out: &mut [Expr; NEAR * 2]) -> Option<i32> {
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
                    out[0] = p.slots[i].expr;
                    return Some(0);
                }
                Err(i) => i,
            };
            if p.children == NONE {
                self.adjacent(id, pos, out);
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
                        out[0] = self.pages[id].slots[pos].expr;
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
/// bytes is writable. The comparator must order native expression values.
#[no_mangle]
pub unsafe extern "C" fn ries_index_new(
    compare: Compare,
    limit: usize,
    bytes: *mut usize,
) -> *mut ExprIndex {
    bytes.write(size_of::<ExprIndex>());
    if limit < size_of::<ExprIndex>() {
        return ptr::null_mut();
    }
    Box::into_raw(Box::new(ExprIndex {
        pages: Pool::new(),
        children: Pool::new(),
        root: NONE,
        depth: 0,
        compare,
        remaining: Some(usize::MAX),
    }))
}

/// # Safety
/// The index is exclusively borrowed. All inserted expressions must outlive it.
/// out points to writable storage. The native comparator imposes numeric order.
#[no_mangle]
pub unsafe extern "C" fn ries_index_insert(
    index: *mut ExprIndex,
    hint: f64,
    expr: Expr,
    available: usize,
    out: *mut Neighbors,
) -> i32 {
    let index = &mut *index;
    let mut near = [ptr::null_mut(); NEAR * 2];
    index.remaining = Some(available);
    let status = index.insert(Slot { hint, expr }, &mut near);
    let status = status.unwrap_or(if index.remaining.is_none() { -2 } else { -1 });
    out.write(Neighbors {
        near,
        reserved: size_of::<ExprIndex>() + index.pages.reserved + index.children.reserved,
    });
    status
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
    fn neighborhoods_and_duplicates_across_splits() {
        // Force many native values to share a hint, including across leaf and
        // internal separators. Compare every answer with a fully ordered map.
        let values: Vec<i32> = (-4096..4096).collect();
        let mut map = BTreeMap::new();
        let mut index = unsafe { Box::from_raw(ries_index_new(compare, usize::MAX, &mut 0)) };
        for i in 0..values.len() * 2 {
            let value = &values[(i * 4051) % 8192];
            let key = *value;
            let expr = ptr::from_ref(value).cast_mut().cast();
            let mut near = [ptr::null_mut(); NEAR * 2];
            let inserted = index
                .insert(
                    Slot {
                        hint: (key / 64) as f64,
                        expr,
                    },
                    &mut near,
                )
                .unwrap();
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
                map.insert(key, expr);
            }
        }
        assert!(index.depth >= 3);
    }
}
