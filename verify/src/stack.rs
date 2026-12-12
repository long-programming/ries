//! A postfix stack and an undo log, backed by the caller's search frame.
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

type Trace = unsafe extern "C" fn(u8, usize, usize, usize, *const Operand);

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
    trace: Option<Trace>,
}

impl Stack {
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
            if let Some(trace) = self.trace {
                trace(
                    1,
                    depth.into(),
                    self.action_len,
                    (self.action_len - usize::from(depth)) / 2,
                    &value,
                );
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
        if let Some(trace) = self.trace {
            unsafe {
                trace(2, usize::from(depth - 1), self.action_len, saved, &value);
            }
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
        if let Some(trace) = self.trace {
            unsafe { trace(5, (depth - 1).into(), 0, 0, &value) };
        }
        (value, depth)
    }

    #[inline]
    pub fn restore(&mut self, start: usize) {
        if let Some(trace) = self.trace {
            for i in (start + 1..=self.action_len).rev() {
                let was_push = usize::from(self.position(i).top) == i;
                let depth = usize::from(self.position(i - 1).depth);
                unsafe {
                    trace(
                        if was_push { 3 } else { 4 },
                        depth,
                        i - 1,
                        (i - 1 - depth) / 2,
                        std::ptr::null(),
                    );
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
            trace: None,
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
