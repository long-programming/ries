//! Optional Linux thread CPU timer for the single-threaded promotion path.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Once;

static TOTAL: AtomicU64 = AtomicU64::new(0);
static START: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) },
        0
    );
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}
fn finish() {
    let start = START.swap(0, Relaxed);
    if start != 0 {
        TOTAL.fetch_add(now() - start, Relaxed);
    }
}
extern "C" fn report() {
    finish(); // An exact match or a match limit can exit during promotion.
    eprintln!("verifier_cpu_ns={}", TOTAL.load(Relaxed));
}
pub struct Timer;
pub fn start() -> Timer {
    static INIT: Once = Once::new();
    INIT.call_once(|| assert_eq!(unsafe { libc::atexit(report) }, 0));
    START.store(now(), Relaxed);
    Timer
}
impl Drop for Timer {
    fn drop(&mut self) {
        finish()
    }
}
