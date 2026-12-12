//! Data crossing the boundary between the search and its callers.
#![forbid(unsafe_code)]
use rug::Float;
use std::fmt;

/// Why the engine returned. Hitting a budget preserves the matches found so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// The level's expression or pruning budget was reached.
    WorkLimit,
    /// Both sides exhausted their allowed expressions.
    Exhausted,
    /// The requested number of improving matches was found.
    MatchLimit,
    /// An exact numerical match triggered an explicit stop.
    ExactMatch,
    /// A match met the minimum-distance stopping condition.
    DistanceLimit,
    /// The next index or history allocation would exceed the byte limit.
    MemoryLimit,
    /// The diagnostic memory monitor requested a stop.
    SlowMemory,
}

/// How an equation improved the previous result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    /// A new best distance, counted toward the match limit.
    Record,
    /// A lower-complexity equation tied at the verifier's precision.
    Simpler,
}

/// A verified equation. Numerical agreement is not a proof of identity.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    /// Left side in RIES postfix notation.
    pub lhs: String,
    /// Right side in RIES postfix notation.
    pub rhs: String,
    /// Human-readable infix form of the same equation.
    pub equation: String,
    /// Sum of the symbol weights of both sides.
    pub complexity: i32,
    /// Refined root in MPFR arithmetic.
    pub root: Float,
    /// Signed root minus the input decimal, before CLI rounding.
    pub offset: Float,
    /// Whether this match improved distance or simplified a tie.
    pub kind: MatchKind,
}

/// Search setup or allocation failed. A valid search can return no matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SearchError {
    InvalidTarget,
    ZeroTarget,
    TargetOutOfRange,
    InvalidLevel,
    InvalidMatchLimit,
    InvalidThreads,
    WorkerUnavailable,
    UnknownSymbol(char),
    MissingConstant,
    MissingOperator,
    Allocation,
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidThreads => {
                return write!(
                    f,
                    "Thread count must be between 1 and {}.",
                    crate::MAX_THREADS
                )
            }
            Self::WorkerUnavailable => "Could not start a generation worker.",
            Self::InvalidTarget => "Expected a decimal target.",
            Self::ZeroTarget => "Target number cannot be zero.",
            Self::TargetOutOfRange => "Target is outside the usable search range.",
            Self::InvalidLevel => "The search level gives an invalid work budget.",
            Self::InvalidMatchLimit => "The match limit must be positive.",
            Self::UnknownSymbol(c) => return write!(f, "Unknown RIES symbol {c:?}."),
            Self::MissingConstant => "You must allow at least one constant symbol.",
            Self::MissingOperator => "You must allow at least one operator symbol.",
            Self::Allocation => "Search allocation failed.",
        })
    }
}
impl std::error::Error for SearchError {}
