//! Option plumbing. Mirrors the micromatch/braces v3 option surface:
//! maxLength, expand, nodupes, noempty, rangeLimit, transform, keepEscaping,
//! keepQuotes, escapeInvalid, step, quantifiers (dead in v3.0.3 — accepted and
//! ignored), capture, wrap, shorthand, strictZeros, relaxZeros.

use std::sync::Arc;

/// The `transform` option. The corpus exercises the three built-in tags;
/// a real JS function can be supplied through the napi layer (`Custom`),
/// which is kept off the hot path (LEARNINGS.md #6 — detected once,
/// branched once).
#[derive(Clone)]
pub enum Transform {
    /// `v => (typeof v === 'number' ? v * 2 : v)`
    Double,
    /// `(v, i) => 'foo/' + String.fromCharCode(v) + '-' + i`
    AlphaFoo,
    /// `v => 'N' + v`
    PrefixN,
    /// A caller-supplied function. Receives the numeric value (number ranges)
    /// or the UTF-16 code (alpha ranges) plus the item index — exactly like
    /// the JS reference.
    Custom(Arc<dyn Fn(f64, usize) -> TransformOut + Send + Sync>),
}

impl std::fmt::Debug for Transform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Transform::Double => write!(f, "Double"),
            Transform::AlphaFoo => write!(f, "AlphaFoo"),
            Transform::PrefixN => write!(f, "PrefixN"),
            Transform::Custom(_) => write!(f, "Custom(..)"),
        }
    }
}

/// What a transform produced. Mirrors the JS reference, where `pad()`
/// distinguishes numbers from strings (`input.padStart` exists only on
/// strings — a number there raises `TypeError: input.padStart is not a
/// function`).
#[derive(Clone, Debug)]
pub enum TransformOut {
    Num(f64),
    Str(Vec<u16>),
    /// A transform call threw: the napi layer captured the JS error and
    /// the fill short-circuits with `BracesError::TransformAborted`
    /// (the entrypoint surfaces the stored JS error instead, so this
    /// never reaches JS unless the stored error was somehow lost).
    Abort,
}

/// `rangeLimit`: a number, or `false` to disable (default 1000).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RangeLimit {
    Num(f64),
    Disabled,
}

impl Default for RangeLimit {
    fn default() -> Self {
        RangeLimit::Num(1000.0)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub max_length: Option<f64>,
    pub expand: bool,
    pub nodupes: bool,
    pub noempty: bool,
    pub range_limit: RangeLimit,
    pub transform: Option<Transform>,
    /// `step` option: fill-range fallback step for ranges without an
    /// explicit `..step`. `None` = unset. Note the JS falsy semantics are
    /// preserved by keeping the raw value (`Some(0.0)` is meaningful —
    /// it makes `exceedsLimit` divide by zero, matching the reference).
    /// `Invalid`/`Symbol`/`BigInt` carry the reference's coercion
    /// behaviour (see `StepVal`); they are resolved in `exceeds_limit`
    /// and `fill`, never here.
    /// This is the step `fill` sees — fill-range reads it through
    /// `{ ...options }`, so only OWN keys reach it (F6 revised: an
    /// inherited `step` is invisible to `fill`). The napi layer sets
    /// this from an own-only read.
    pub step: Option<StepVal>,
    /// The `step` value as `exceedsLimit` sees it: `expand.js` reads
    /// `options.step` by direct property access, so INHERITED keys
    /// count here even though `fill` never sees them. The napi layer
    /// sets this from a property-access read; the core never uses it
    /// outside `exceeds_limit`. (F6 revised — the split is what makes
    /// `{1..1500}` + inherited `step: 2` return 1500 items while
    /// `{1..5..2}` + inherited `step: 2` still throws RangeError.)
    pub limit_step: Option<StepVal>,
    pub keep_escaping: bool,
    pub keep_quotes: bool,
    pub escape_invalid: bool,
    pub capture: Option<bool>,
    pub wrap: Option<bool>,
    pub shorthand: Option<bool>,
    pub strict_zeros: Option<bool>,
    pub relax_zeros: Option<bool>,
}

/// The `step` option value, kept raw so JS falsy semantics survive.
#[derive(Clone, Debug)]
pub enum StepVal {
    Num(f64),
    Str(Vec<u16>),
    /// Function step: fill-range returns `[]` for any function step
    /// (verified live: `fill('1','5',{step:()=>99})` === `[]`, and
    /// braces expand/compile fall back to the literal). The numeric
    /// step falls through to invalid.
    Invalid,
    /// `Symbol` step: coercion throws
    /// `TypeError: Cannot convert a Symbol value to a number` exactly
    /// where the reference coerces it — `exceedsLimit` (numeric ranges)
    /// or `fill-range`'s `isNumber` (alpha ranges / compile path).
    Symbol,
    /// `BigInt` step: `Number(bigint)` converts in `exceedsLimit`, but
    /// `+bigint` throws in `fill-range`'s `isNumber`. The coerced f64
    /// is kept for the `exceedsLimit` slot; `fill` throws. An INHERITED
    /// BigInt step never reaches `fill` (see `Options::step`), so it
    /// only ever converts in `exceedsLimit` — `{1..5}` + inherited
    /// `step: 10n` returns values, it does not throw.
    BigInt(f64),
}

impl Options {
    /// Parse-level options shared by parse/stringify.
    pub fn for_parse(&self) -> ParseOpts {
        ParseOpts {
            keep_escaping: self.keep_escaping,
            keep_quotes: self.keep_quotes,
            max_length: self.max_length,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ParseOpts {
    pub keep_escaping: bool,
    pub keep_quotes: bool,
    pub max_length: Option<f64>,
}
