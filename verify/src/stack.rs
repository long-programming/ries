//! A postfix stack and an undo log, backed by the caller's search frame.
use crate::scalar::{native_precision, Machine, Real};
use std::mem::MaybeUninit;

#[repr(C, align(16))]
#[derive(Copy, Clone)]
pub struct Raw(pub [MaybeUninit<u8>; 16]);

impl Raw {
    pub fn new<T: Copy>(v: T) -> Self {
        const {
            assert!(size_of::<T>() <= 16);
        }
        let mut raw = Raw([MaybeUninit::uninit(); 16]);
        unsafe {
            raw.0.as_mut_ptr().cast::<T>().write_unaligned(v);
        }
        raw
    }

    /// The participating C backend determines the initialized members.
    pub unsafe fn read<T: Copy>(&self) -> T {
        const {
            assert!(size_of::<T>() <= 16);
        }
        self.0.as_ptr().cast::<T>().read_unaligned()
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Operand {
    pub value: Raw,
    pub dx: f64,
    pub tag: i16,
}

// A push stores its operand once at its action index. Its predecessor is
// the top immediately before that push. Each action records the resulting
// stack top and depth, so backtracking any number of actions is constant time.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Position {
    top: u16,
    depth: u16,
}

#[repr(C)]
pub struct Stack {
    values: *mut Operand,
    history: *mut Position,
    pub action_len: usize,
    capacity: usize,
    max_saved: usize,
    max_actions: usize,
    trace: *const Machine,
}

impl Stack {
    #[cold]
    fn log(&self, action: &std::ffi::CStr, index: u16, v: &Operand, saved: Option<usize>) {
        unsafe {
            let m = &*self.trace;
            let value = native_precision!(m, N, N::load(v.value, m).double());
            libc::printf(
                c"%s %d %g (%g)%x".as_ptr(),
                action.as_ptr(),
                i32::from(index),
                value,
                v.dx,
                i32::from(v.tag),
            );
            if action != c"peek" {
                libc::printf(c" '%zu'".as_ptr(), self.action_len);
            }
            if let Some(n) = saved {
                libc::printf(c" .%zu.".as_ptr(), n);
            }
            libc::putchar(10);
        }
    }

    #[inline]
    fn position(&self, at: usize) -> Position {
        unsafe { *self.history.add(at) }
    }
    #[inline]
    fn record(&mut self, top: u16, depth: u16) {
        self.action_len += 1;
        unsafe {
            self.history
                .add(self.action_len)
                .write(Position { top, depth });
        }
    }
    #[inline]
    pub fn push(&mut self, value: Operand) -> Result<(), i16> {
        let Position { depth, .. } = self.position(self.action_len);
        if usize::from(depth) == self.capacity {
            return Err(-16);
        }
        if self.action_len == self.max_actions {
            return Err(-14);
        }
        let next = self.action_len + 1;
        unsafe {
            if !self.trace.is_null() {
                self.log(c"push", depth, &value, None);
            }
            self.values.add(next).write(value);
        }
        self.record(next as u16, depth + 1);
        Ok(())
    }

    #[inline]
    pub fn pop(&mut self) -> Result<Operand, i16> {
        let Position { top, depth } = self.position(self.action_len);
        if depth == 0 {
            return Err(-17);
        }
        let saved = (self.action_len - usize::from(depth)) / 2;
        if saved == self.max_saved || self.action_len == self.max_actions {
            return Err(-14);
        }
        let value = unsafe { *self.values.add(top.into()) };
        if !self.trace.is_null() {
            self.log(c"pop", depth - 1, &value, Some(saved));
        }
        self.record(self.position(usize::from(top - 1)).top, depth - 1);
        Ok(value)
    }

    #[inline]
    pub fn top(&self) -> Option<(Operand, u16)> {
        let Position { top, depth } = self.position(self.action_len);
        (depth != 0).then(|| (unsafe { *self.values.add(top.into()) }, depth))
    }

    #[inline]
    pub fn peek(&self) -> (Operand, u16) {
        let (value, depth) = self.top().expect("peek requires an evaluated prefix");
        if !self.trace.is_null() {
            self.log(c"peek", depth - 1, &value, None);
        }
        (value, depth)
    }

    #[inline]
    pub fn restore(&mut self, start: usize) {
        if !self.trace.is_null() {
            for i in (start + 1..=self.action_len).rev() {
                let push = usize::from(self.position(i).top) == i;
                unsafe {
                    libc::puts(if push { c"undo-push" } else { c"undo-pop" }.as_ptr());
                }
            }
        }
        self.action_len = start;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restores_earlier_branches_after_underflow_and_overflow() {
        let operand = |dx| Operand {
            value: Raw::new(dx),
            dx,
            tag: 6,
        };
        let mut values = [operand(0.); 7];
        let mut history = [Position::default(); 7];
        let mut s = Stack {
            values: values.as_mut_ptr(),
            history: history.as_mut_ptr(),
            action_len: 0,
            capacity: 2,
            max_saved: 2,
            max_actions: 6,
            trace: std::ptr::null(),
        };
        assert_eq!(s.pop().err(), Some(-17));
        s.push(operand(2.)).unwrap();
        s.push(operand(3.)).unwrap();
        assert_eq!(s.push(operand(1.)).err(), Some(-16));
        assert_eq!(s.pop().unwrap().dx, 3.);
        assert_eq!(s.pop().unwrap().dx, 2.);
        s.push(operand(6.)).unwrap();
        assert_eq!(s.pop().err(), Some(-14));
        s.restore(2);
        assert_eq!(s.pop().unwrap().dx, 3.);
        s.push(operand(9.)).unwrap();
        assert_eq!(s.pop().unwrap().dx, 9.);
        s.restore(0);
        assert_eq!(s.pop().err(), Some(-17));
    }
}
