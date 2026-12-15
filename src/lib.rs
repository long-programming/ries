//! Search for equations near a decimal target without running the RIES CLI.
//! Each call owns its search state and ignores command-line profiles.
//!
//! ```
//! use ries::SearchOptions;
//!
//! let options = SearchOptions { level: 1, solve_for_x: true, ..Default::default() };
//! let result = options.search("1.25331413731550025")?;
//! let best = result.best().unwrap();
//! assert_eq!(best.equation, "x = sqrt(pi/2)");
//! assert!(best.offset > 0 && best.offset < 1.21e-18);
//! # Ok::<(), ries::SearchError>(())
//! ```
//! The high-precision numerical check provides evidence for a conjecture.
//! It does not certify that a root exists.
#![forbid(unsafe_code)]
#![deny(missing_docs)]
pub mod recognize;

use ries_verify::{Destination, Settings};
use std::{ffi::CString, time::Duration};

pub use ries_verify::Float;
#[doc(inline)]
pub use ries_verify::{Match, MatchKind, Restriction, SearchError, StopReason, MAX_THREADS};

/// Arithmetic for candidate generation. Both modes verify with at least 256 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Precision {
    /// Extended precision, the default unless built with the `double` feature.
    Extended,
    /// IEEE binary64.
    Double,
}

/// Reusable search configuration. Defaults match `ries -p`.
#[derive(Clone, Debug)]
pub struct SearchOptions {
    /// Work level, starting at -4. Each increment quadruples the budget.
    pub level: i32,
    /// Total thread budget, including the index owner (1..=[`MAX_THREADS`]).
    /// Defaults to one. Small passes always run serially.
    pub threads: usize,
    /// Candidate arithmetic for this call.
    pub precision: Precision,
    /// Attempt to isolate x before verifying an equation.
    pub solve_for_x: bool,
    /// Keep the left side fixed at x.
    pub one_sided: bool,
    /// Stop at a numerical exact match.
    pub stop_on_exact: bool,
    /// Maximum number of record improvements, excluding simpler ties.
    pub max_matches: u32,
    /// Byte limit for the search index and history, excluding other process memory.
    pub max_memory_bytes: Option<usize>,
    /// Allowed subexpression class. Integer mode falls back to rational for
    /// noninteger targets or integers beyond the precision's safe range.
    pub restriction: Restriction,
    /// Optional RIES symbol codes, as in `-Sx2W`. The variable x is implicit.
    pub symbols: Option<String>,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            level: 2,
            threads: 1,
            precision: if cfg!(feature = "double") {
                Precision::Double
            } else {
                Precision::Extended
            },
            solve_for_x: false,
            one_sided: false,
            stop_on_exact: false,
            max_matches: 100,
            max_memory_bytes: None,
            restriction: Restriction::Unrestricted,
            symbols: None,
        }
    }
}

/// Owned results in discovery order. A completed search can have no matches.
#[derive(Debug, Clone)]
pub struct SearchResult {
    /// Verified records and distinct simpler ties.
    pub matches: Vec<Match>,
    /// What ended this search, including any configured resource limit.
    pub stop_reason: StopReason,
    /// Work performed during this call.
    pub stats: SearchStats,
}

impl SearchResult {
    /// Closest match found, preferring the last simpler equation on a tie.
    pub fn best(&self) -> Option<&Match> {
        self.matches.last()
    }
}

/// The expression counts cover completed passes, as in the CLI summary.
#[derive(Debug, Clone)]
pub struct SearchStats {
    /// Expressions generated across both sides.
    pub generated: u64,
    /// Dead ends pruned across both sides.
    pub pruned: u64,
    /// Distinct expressions retained across both sides.
    pub retained: u64,
    /// Candidate pairs compared.
    pub comparisons: u64,
    /// Calls to the high-precision verifier.
    pub verifications: u64,
    /// Bytes reserved for the index and history.
    pub memory_bytes: u64,
    /// Peak number of threads used for a pass, including the index owner.
    pub threads_used: usize,
    /// Wall time including setup.
    pub elapsed: Duration,
}

/// Search using the default options. See [`SearchOptions::search`].
pub fn search(target: &str) -> Result<SearchResult, SearchError> {
    SearchOptions::default().search(target)
}

impl SearchOptions {
    /// Search a nonzero decimal target, preserving its spelling for MPFR.
    /// Invalid input or configuration returns [`SearchError`]. Reaching the
    /// memory limit returns partial results with [`StopReason::MemoryLimit`].
    pub fn search(&self, target: &str) -> Result<SearchResult, SearchError> {
        let mut settings = Settings::new(self.precision == Precision::Double);
        if !(1..=MAX_THREADS).contains(&self.threads) {
            return Err(SearchError::InvalidThreads);
        }
        settings.threads = self.threads;
        settings.level = self.level.into();
        if self.level < -4 || !(15.0 * settings.budget()).is_finite() {
            return Err(SearchError::InvalidLevel);
        }
        if self.max_matches == 0 {
            return Err(SearchError::InvalidMatchLimit);
        }
        settings.max_matches = self.max_matches.into();
        settings.max_memory = self.max_memory_bytes.unwrap_or(usize::MAX);
        settings.solve_for_x = self.solve_for_x;
        settings.one_sided = self.one_sided;
        settings.exact_exit = self.stop_on_exact;
        settings.restrict(self.restriction);
        if let Some(symbols) = &self.symbols {
            for c in symbols.chars() {
                if !c.is_ascii() || !Settings::valid_symbol(c as u8) {
                    return Err(SearchError::UnknownSymbol(c));
                }
            }
            settings.only(symbols.as_bytes());
        }
        let target = CString::new(target).map_err(|_| SearchError::InvalidTarget)?;
        settings.read_target(&target)?;
        settings.configure_machine();
        let registry = settings.registry()?;
        let run = settings.run(&registry, Destination::Collect)?;
        let s = run.stats;
        Ok(SearchResult {
            matches: run.matches,
            stop_reason: run.stop_reason,
            stats: SearchStats {
                generated: s.generated[2] as u64,
                pruned: s.pruned.iter().sum::<f64>() as u64,
                retained: (s.retained[0] + s.retained[1]) as u64,
                comparisons: s.comparisons,
                verifications: s.verifications,
                memory_bytes: s.memory_bytes,
                threads_used: s.threads_used,
                elapsed: Duration::from_secs_f64(s.seconds),
            },
        })
    }
}
