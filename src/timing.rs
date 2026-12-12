//! Elapsed search time and the optional -DM memory slowdown diagnostic.
use libc::{c_int, c_long, printf};
use std::cell::RefCell;
use std::time::Instant;

thread_local! {
    static START: Instant = Instant::now();
    static MEMORY: RefCell<Monitor> = RefCell::default();
}

#[no_mangle]
pub extern "C" fn ries_elapsed() -> f64 {
    START.with(|time| time.elapsed().as_secs_f64())
}

#[derive(Default)]
struct Monitor {
    bytes: usize,
    last_time: f64,
    last_report_kib: c_long,
    average: f64,
    fast: f64,
    slowdown: f64,
    run: u32,
    longest: u32,
    recent: u16,
}

impl Monitor {
    fn observe(&mut self, rate: f64, ratio: f64, threshold: f64, kib: c_long) -> bool {
        let decay = if kib < 20480 { 0.9 } else { 0.993 };
        let smooth = |old, sample| {
            if old == 0.0 {
                sample
            } else {
                decay * old + (1.0 - decay) * sample
            }
        };
        self.average = smooth(self.average, rate);
        if rate < self.average {
            self.fast = smooth(self.fast, rate);
        }
        let slow = ratio > self.slowdown * threshold;
        self.run = if slow { self.run + 1 } else { 0 };
        self.longest = self.longest.max(self.run);
        // Preserve the original nine most recent samples (bits 1 through 9).
        self.recent = ((self.recent | u16::from(slow)) << 1) & 1023;
        self.slowdown = smooth(self.slowdown, ratio);
        slow
    }
}

// The CLI is single-threaded. The counters cover the work since the last
// full MiB of reservations. printf shares the rest of the CLI's output stream.
#[no_mangle]
pub extern "C" fn ries_memory_sample(
    bytes: usize,
    kib: c_long,
    exec: &mut c_long,
    cv: &mut c_long,
    threshold: f64,
    minimum: f64,
) -> c_int {
    MEMORY.with_borrow_mut(|state| {
        state.bytes += bytes;
        if state.bytes < 1024 * 1024 {
            return 0;
        }
        let now = ries_elapsed();
        let rate = (now - state.last_time) * 1.0e6 / state.bytes as f64;
        state.last_time = now;
        state.bytes = 0;
        let expected = (*exec as f64 + 1.0) / 4.0e6 + (*cv as f64 + 1.0) / 2.5e6;
        let ratio = rate / expected;
        let previous = state.slowdown;
        let slow = state.observe(rate, ratio, threshold, kib);
        unsafe {
            printf(
                c"%4ld MiB, ex%8ld, cv%7ld: %6.3g/%6.3g = %6.3g".as_ptr(),
                (kib + 512) / 1024,
                *exec,
                *cv,
                rate,
                expected,
                ratio,
            );
            if slow {
                printf(c" >%6.3g".as_ptr(), previous);
            } else {
                printf(c"        ".as_ptr());
            }
        }
        *exec = 0;
        *cv = 0;
        let mut stop = false;
        if kib >= state.last_report_kib + 10240 {
            unsafe {
                printf(
                    c" avg %6.3g, run %u (%6.3g ; %6.3g sec/MB)".as_ptr(),
                    state.slowdown,
                    state.longest,
                    state.average,
                    state.fast,
                );
            }
            state.longest = 0;
            state.last_report_kib = kib;
            stop = kib as f64 * 1024.0 > minimum && state.recent.count_ones() >= 3;
        }
        unsafe {
            libc::putchar(10);
        }
        stop.into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_samples_expire_and_fast_samples_update_the_baseline() {
        let mut monitor = Monitor::default();
        for ratio in [1.0, 3.0, 5.0] {
            assert!(monitor.observe(1.0, ratio, 2.0, 2048));
        }
        assert_eq!(monitor.recent.count_ones(), 3);
        assert_eq!(monitor.longest, 3);
        for _ in 0..9 {
            assert!(!monitor.observe(0.5, 0.5, 2.0, 20480));
        }
        assert_eq!(monitor.recent, 0);
        assert_eq!(monitor.run, 0);
        assert_eq!(monitor.fast, 0.5);
    }
}
