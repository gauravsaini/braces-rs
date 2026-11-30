//! napi-rs binding for braces-core — drop-in for micromatch/braces v3.
//!
//! Boundary rules from the ajv-napi learnings (LEARNINGS.md):
//! - mimalloc global allocator with the per-target cfg matrix (#7),
//! - typed args only — no serde_json::Value deep conversion (#2),
//! - plain typed returns — Vec<String>, no wrapper structs (#3),
//! - no JS callbacks on the hot path: a user `transform` function is an
//!   explicit opt-in, detected once, and never touched when unused (#6),
//! - errors mapped lazily with `Error::from_reason` (#5).
//!
//! Transform bridge (G1): the JS `transform` callback runs through
//! `call_js_transform`, which reads the result type with the named
//! `napi::sys::ValueType` constants (`napi_number` / `napi_string` — never
//! hardcoded ints), coerces any other JS return type via `String(val)`,
//! propagates a throwing transform as the original `Name: message`, and
//! never holds the `TRANSFORM_FN` borrow across the JS call (re-entrancy).
//! A `TransformGuard` (RAII) saves/restores the previous callback so nested
//! `braces.*` calls and `?` early returns restore cleanly.
//!
//! Panic boundary (G19): every `#[napi]` entrypoint body runs inside
//! `guard()`, which turns a Rust panic into a JS `Error` via
//! `std::panic::catch_unwind`. (napi-rs itself does NOT convert panics —
//! an uncaught panic aborts the Node process with SIGABRT.)

#![deny(clippy::all)]

use braces_core::api::{self, Value as CoreValue};
use braces_core::ast::{Ast, Node, NodeType};
use braces_core::options::{StepVal, TransformOut};
use braces_core::{BracesError, Options, RangeLimit, Transform};
use napi::bindgen_prelude::*;
use napi::bindgen_prelude::{TypeName, ValidateNapiValue};
use napi::{Env, JsFunction, JsObject, JsString, JsUnknown, NapiRaw, ValueType};
use napi_derive::napi;
use std::cell::RefCell;
use std::ffi::CString;
use std::sync::Arc;

#[cfg(not(any(target_arch = "arm", target_os = "freebsd", target_family = "wasm")))]
#[global_allocator]
static ALLOC: mimalloc_safe::MiMalloc = mimalloc_safe::MiMalloc;

/// Options object mirroring the micromatch/braces v3 option surface.
#[napi(object)]
pub struct BracesOptions {
    pub max_length: Option<f64>,
    pub expand: Option<bool>,
    pub nodupes: Option<bool>,
    pub noempty: Option<bool>,
    pub range_limit: Option<Either<f64, bool>>,
    pub transform: Option<Either<String, JsFunction>>,
    /// A truthy, non-function, non-string `transform` (e.g. `42`, `{}`):
    /// the reference fails lazily with `TypeError: format is not a
    /// function` the first time a range is filled — never eagerly.
    pub transform_invalid: bool,
    pub keep_escaping: Option<bool>,
    pub keep_quotes: Option<bool>,
    pub escape_invalid: Option<bool>,
    /// NOTE: `step` is deliberately NOT a field here — its
    /// number-or-string type cannot express function / Symbol / BigInt
    /// steps (F5). It is read separately by `opt_step` and passed to
    /// `to_core_options` as a `StepVal`.
    pub quantifiers: Option<bool>,
    pub capture: Option<bool>,
    pub wrap: Option<bool>,
    pub shorthand: Option<bool>,
    pub strict_zeros: Option<bool>,
    pub relax_zeros: Option<bool>,
}

fn err(e: BracesError) -> Error {
    // The reason carries `Name: message`; the hand-written wrapper maps it
    // back to a typed JS error (RangeError/SyntaxError/TypeError) so the
    // drop-in surface keeps instanceof fidelity.
    Error::from_reason(e.to_js_string())
}

thread_local! {
    /// Active JS transform callback for the current synchronous call
    /// (LEARNINGS.md #6: no env plumbing when no callback is registered).
    static TRANSFORM_FN: RefCell<Option<(napi::sys::napi_env, napi::sys::napi_value)>> =
        RefCell::new(None);
    /// A transform failure, to be raised by the entrypoint after the
    /// core call returns (the transform itself runs deep inside `fill`,
    /// which has no error channel for it). First failure wins — the
    /// reference throws the first transform error.
    static TRANSFORM_ERROR: RefCell<Option<StoredTransformError>> =
        RefCell::new(None);
}

/// RAII save/restore for `TRANSFORM_FN`: installing a (nested) callback
/// saves the previous one and restores it on drop, so nested `braces.*`
/// calls and `?` early returns can never leak a stale callback.
struct TransformGuard {
    prev: Option<(napi::sys::napi_env, napi::sys::napi_value)>,
}

impl TransformGuard {
    fn new(next: Option<(napi::sys::napi_env, napi::sys::napi_value)>) -> Self {
        let prev = TRANSFORM_FN.with(|c| {
            let mut slot = c.borrow_mut();
            let prev = *slot;
            if let Some(n) = next {
                *slot = Some(n);
            }
            prev
        });
        TransformGuard { prev }
    }
}

impl Drop for TransformGuard {
    fn drop(&mut self) {
        TRANSFORM_FN.with(|c| *c.borrow_mut() = self.prev);
    }
}

/// What a failed transform left behind. `Rendered` is an `Error`
/// (rendered `"Name: message"`, plain `Error` as the message alone —
/// F7); `RawThrown` marks a non-`Error` thrown value that was re-thrown
/// RAW immediately at capture time (`napi_throw`) and is still pending
/// as a JS exception — the reference throws its own value
/// (`throw 'oops'` throws the string, not an `Error`).
/// A reference cannot hold it instead: `napi_create_reference` rejects
/// primitives (verified live: strings fail with `napi_invalid_arg`,
/// objects succeed), and a thrown value is usually a primitive. The
/// pending exception is safe through the unwind: after capture, `fill`
/// aborts and the core is pure Rust — no N-API call runs before the
/// entrypoint returns the dummy `Error`, and napi-rs's `throw_into`
/// re-throws the pending exception instead of it.
enum StoredTransformError {
    Rendered(String),
    RawThrown,
}

fn set_transform_error(msg: String) {
    TRANSFORM_ERROR.with(|c| {
        let mut slot = c.borrow_mut();
        if slot.is_none() {
            *slot = Some(StoredTransformError::Rendered(msg));
        }
    });
}

fn take_transform_error() -> Option<Error> {
    let stored = TRANSFORM_ERROR.with(|c| c.borrow_mut().take())?;
    match stored {
        StoredTransformError::Rendered(msg) => Some(Error::from_reason(msg)),
        StoredTransformError::RawThrown => {
            // The raw value is already pending (thrown at capture time).
            // Return a dummy `Error` only: napi-rs's `throw_into`
            // re-throws the pending exception instead of it, so the
            // caller sees the raw value. No N-API call here — one is
            // already pending.
            Some(Error::from_reason(
                "transform threw an exception".to_string(),
            ))
        }
    }
}

/// Read a JS string value as UTF-16 units (no UTF-8 transcode).
unsafe fn read_string_utf16(
    env: napi::sys::napi_env,
    value: napi::sys::napi_value,
) -> Option<Vec<u16>> {
    let mut len = 0usize;
    if napi::sys::napi_get_value_string_utf16(
        env,
        value,
        std::ptr::null_mut(),
        0,
        &mut len,
    ) != napi::sys::Status::napi_ok
    {
        return None;
    }
    let mut buf = vec![0u16; len + 1];
    let mut written = 0usize;
    if napi::sys::napi_get_value_string_utf16(
        env,
        value,
        buf.as_mut_ptr(),
        len + 1,
        &mut written,
    ) != napi::sys::Status::napi_ok
    {
        return None;
    }
    buf.truncate(written);
    Some(buf)
}

/// `String(value)` through the global `String` function — the exact JS
/// semantics the reference relies on (`String(val)` in fill-range).
/// `napi_coerce_to_string` (abstract `ToString`) is NOT equivalent: it
/// throws on symbols, while `String(symbol)` returns `'Symbol(...)'`.
/// Returns `None` on any failure (leaving any JS exception pending for
/// the caller to capture).
unsafe fn js_to_string(
    env: napi::sys::napi_env,
    value: napi::sys::napi_value,
) -> Option<Vec<u16>> {
    let mut global: napi::sys::napi_value = std::ptr::null_mut();
    if napi::sys::napi_get_global(env, &mut global) != napi::sys::Status::napi_ok {
        return None;
    }
    let cname = CString::new("String").ok()?;
    let mut string_fn: napi::sys::napi_value = std::ptr::null_mut();
    if napi::sys::napi_get_named_property(env, global, cname.as_ptr(), &mut string_fn)
        != napi::sys::Status::napi_ok
    {
        return None;
    }
    let mut coerced: napi::sys::napi_value = std::ptr::null_mut();
    if napi::sys::napi_call_function(env, global, string_fn, 1, &value, &mut coerced)
        != napi::sys::Status::napi_ok
    {
        return None;
    }
    read_string_utf16(env, coerced)
}

/// `Number(value)` through the global `Number` function — the exact JS
/// `ToNumber` semantics. `napi_coerce_to_number` throws
/// `TypeError: Cannot convert a BigInt value to a number` for BigInt
/// inputs in this environment (verified live: `rangeLimit: 10n` and
/// `step: 10n` both throw through it), while `Number(10n)` converts
/// fine — so BigInt values are coerced through the JS function, not
/// the N-API call. Returns the pending JS exception as an `Err` when
/// the conversion itself throws (e.g. a throwing `valueOf`).
unsafe fn js_to_number(
    env: napi::sys::napi_env,
    value: napi::sys::napi_value,
) -> Result<f64> {
    let fail = |env: napi::sys::napi_env| -> Error {
        let mut exc: napi::sys::napi_value = std::ptr::null_mut();
        let st = napi::sys::napi_get_and_clear_last_exception(env, &mut exc);
        if st == napi::sys::Status::napi_ok && !exc.is_null() {
            return Error::from_reason(exception_to_string(env, exc));
        }
        Error::from_reason("TypeError: Number(value) failed")
    };
    let mut global: napi::sys::napi_value = std::ptr::null_mut();
    if napi::sys::napi_get_global(env, &mut global) != napi::sys::Status::napi_ok {
        return Err(fail(env));
    }
    let cname = match CString::new("Number") {
        Ok(c) => c,
        Err(_) => return Err(fail(env)),
    };
    let mut number_fn: napi::sys::napi_value = std::ptr::null_mut();
    if napi::sys::napi_get_named_property(env, global, cname.as_ptr(), &mut number_fn)
        != napi::sys::Status::napi_ok
    {
        return Err(fail(env));
    }
    let mut coerced: napi::sys::napi_value = std::ptr::null_mut();
    if napi::sys::napi_call_function(env, global, number_fn, 1, &value, &mut coerced)
        != napi::sys::Status::napi_ok
    {
        return Err(fail(env));
    }
    let mut d = 0.0f64;
    if napi::sys::napi_get_value_double(env, coerced, &mut d)
        != napi::sys::Status::napi_ok
    {
        return Err(fail(env));
    }
    Ok(d)
}

/// Render a thrown JS value as `"Name: message"` (or `String(value)` when
/// it has no name/message, e.g. `throw 'oops'`). Called immediately after
/// `napi_call_function` reports a pending exception.
unsafe fn exception_to_string(
    env: napi::sys::napi_env,
    exc: napi::sys::napi_value,
) -> String {
    let prop = |name: &str| -> Option<Vec<u16>> {
        let cname = CString::new(name).ok()?;
        let mut v: napi::sys::napi_value = std::ptr::null_mut();
        if napi::sys::napi_get_named_property(env, exc, cname.as_ptr(), &mut v)
            != napi::sys::Status::napi_ok
        {
            return None;
        }
        let mut ty: napi::sys::napi_valuetype = 0;
        if napi::sys::napi_typeof(env, v, &mut ty) != napi::sys::Status::napi_ok
            || ty == napi::sys::ValueType::napi_undefined
        {
            return None;
        }
        let mut coerced: napi::sys::napi_value = std::ptr::null_mut();
        if napi::sys::napi_coerce_to_string(env, v, &mut coerced)
            != napi::sys::Status::napi_ok
        {
            return None;
        }
        read_string_utf16(env, coerced)
    };
    let name = prop("name").map(|u| String::from_utf16_lossy(&u));
    let message = prop("message").map(|u| String::from_utf16_lossy(&u));
    match (name, message) {
        // A plain `Error` renders as its message alone: the reference
        // throws `boom`, not `Error: boom` (F7 — the old code double-
        // prefixed it). Named errors keep `Name: message`.
        (Some(n), Some(m)) if n == "Error" => m,
        (Some(n), Some(m)) => format!("{n}: {m}"),
        _ => match js_to_string(env, exc) {
            Some(units) => String::from_utf16_lossy(&units),
            None => "transform threw an exception".to_string(),
        },
    }
}

/// `true` when the thrown JS value is an `Error` instance, checked
/// with `instanceof Error` through the global constructor — so a plain
/// object with a `name` field does not count, and a cross-realm `Error`
/// (which `instanceof` misses) is re-thrown raw like the reference.
unsafe fn thrown_is_error(env: napi::sys::napi_env, exc: napi::sys::napi_value) -> bool {
    let mut global: napi::sys::napi_value = std::ptr::null_mut();
    if napi::sys::napi_get_global(env, &mut global) != napi::sys::Status::napi_ok {
        return false;
    }
    let cname = match CString::new("Error") {
        Ok(c) => c,
        Err(_) => return false,
    };
    let mut ctor: napi::sys::napi_value = std::ptr::null_mut();
    if napi::sys::napi_get_named_property(env, global, cname.as_ptr(), &mut ctor)
        != napi::sys::Status::napi_ok
    {
        return false;
    }
    let mut result = false;
    napi::sys::napi_instanceof(env, exc, ctor, &mut result) == napi::sys::Status::napi_ok
        && result
}

/// Turn a captured JS exception into the `Error` the entrypoint
/// returns — or, for a non-`Error` value, re-throw it RAW right now
/// (`napi_throw`) and return a dummy `Error` (napi-rs re-throws the
/// pending exception instead of it). The reference throws its own
/// value; `throw 'oops'` must reach the caller as the string, and
/// `throw null` as null — not as an `Error` wrapper. (F7 follow-up.)
unsafe fn throw_captured(env: napi::sys::napi_env, exc: napi::sys::napi_value) -> Error {
    if thrown_is_error(env, exc) {
        return Error::from_reason(exception_to_string(env, exc));
    }
    let rendered = exception_to_string(env, exc);
    let _ = napi::sys::napi_throw(env, exc);
    Error::from_reason(rendered)
}

/// Capture a pending JS exception (if any) into `TRANSFORM_ERROR` and
/// clear it from the env, so no further N-API call runs with an exception
/// pending. Must be called immediately after `napi_call_function` fails.
/// An `Error` is rendered (F7); any other value is kept alive by a
/// reference for a raw re-throw at the entrypoint.
unsafe fn capture_transform_error(env: napi::sys::napi_env) {
    let mut exc: napi::sys::napi_value = std::ptr::null_mut();
    let status = napi::sys::napi_get_and_clear_last_exception(env, &mut exc);
    if status == napi::sys::Status::napi_ok && !exc.is_null() {
        if thrown_is_error(env, exc) {
            set_transform_error(exception_to_string(env, exc));
        } else {
            // Non-`Error`: re-throw the raw value NOW (see the
            // `RawThrown` docs) and mark the slot so the entrypoint
            // returns a dummy `Error` instead of rendering one.
            let _ = napi::sys::napi_throw(env, exc);
            TRANSFORM_ERROR.with(|c| {
                let mut slot = c.borrow_mut();
                if slot.is_none() {
                    *slot = Some(StoredTransformError::RawThrown);
                }
            });
        }
    } else {
        set_transform_error("TypeError: transform threw an exception".to_string());
    }
}

fn call_js_transform(v: f64, i: usize) -> TransformOut {
    // A previous transform call already failed: never make further N-API
    // calls — the entrypoint surfaces the stored error when fill returns.
    // Abort short-circuits `fill` immediately (F7).
    if TRANSFORM_ERROR.with(|c| c.borrow().is_some()) {
        return TransformOut::Abort;
    }
    // Copy the callback out and DROP the borrow before any JS runs: a
    // transform that re-enters `braces.*` must be able to install its own
    // callback without tripping `RefCell already borrowed`.
    let Some((env, func)) = TRANSFORM_FN.with(|c| *c.borrow()) else {
        return TransformOut::Str(Vec::new());
    };
    unsafe {
        let mut global: napi::sys::napi_value = std::ptr::null_mut();
        if napi::sys::napi_get_global(env, &mut global) != napi::sys::Status::napi_ok {
            set_transform_error("TypeError: transform threw an exception".to_string());
            return TransformOut::Abort;
        }
        let mut num: napi::sys::napi_value = std::ptr::null_mut();
        let mut idx: napi::sys::napi_value = std::ptr::null_mut();
        if napi::sys::napi_create_double(env, v, &mut num) != napi::sys::Status::napi_ok
            || napi::sys::napi_create_double(env, i as f64, &mut idx)
                != napi::sys::Status::napi_ok
        {
            set_transform_error("TypeError: transform threw an exception".to_string());
            return TransformOut::Abort;
        }
        let args = [num, idx];
        let mut result: napi::sys::napi_value = std::ptr::null_mut();
        let status = napi::sys::napi_call_function(
            env,
            global,
            func,
            2,
            args.as_ptr(),
            &mut result,
        );
        if status != napi::sys::Status::napi_ok {
            // Propagate the JS exception immediately: capture it, and
            // short-circuit `fill` via `TransformOut::Abort` (F7).
            capture_transform_error(env);
            return TransformOut::Abort;
        }
        let mut ty: napi::sys::napi_valuetype = 0;
        if napi::sys::napi_typeof(env, result, &mut ty) != napi::sys::Status::napi_ok {
            set_transform_error("TypeError: transform threw an exception".to_string());
            return TransformOut::Abort;
        }
        if ty == napi::sys::ValueType::napi_number {
            let mut d = 0.0f64;
            if napi::sys::napi_get_value_double(env, result, &mut d)
                != napi::sys::Status::napi_ok
            {
                set_transform_error("TypeError: transform threw an exception".to_string());
                return TransformOut::Abort;
            }
            // A number stays a number: the core raises
            // `PadStartOnNumber` for padded ranges, exactly like the
            // reference's `input.padStart is not a function`.
            TransformOut::Num(d)
        } else if ty == napi::sys::ValueType::napi_string {
            match read_string_utf16(env, result) {
                Some(units) => TransformOut::Str(units),
                None => {
                    set_transform_error(
                        "TypeError: transform threw an exception".to_string(),
                    );
                    TransformOut::Abort
                }
            }
        } else {
            // Any other JS type: `String(val)`, exactly like the
            // reference's pad/concat path for non-padded ranges
            // (booleans, null, undefined, objects, arrays, symbols,
            // bigints, promises). Known residual divergence: on a PADDED
            // range the reference throws `input.padStart is not a
            // function` for these, while the core can only pad strings —
            // the core has no third `TransformOut` variant (see report).
            match js_to_string(env, result) {
                Some(units) => TransformOut::Str(units),
                None => {
                    capture_transform_error(env);
                    TransformOut::Abort
                }
            }
        }
    }
}

/// The lazy `TypeError: format is not a function` for a truthy,
/// non-callable `transform` (string tag or other value): the reference
/// only fails when a range is actually filled, so the failure is raised
/// from the transform callback itself, not at option-conversion time.
fn invalid_transform() -> Transform {
    Transform::Custom(Arc::new(|_, _| {
        set_transform_error("TypeError: format is not a function".to_string());
        TransformOut::Str(Vec::new())
    }))
}

fn to_core_options(
    o: Option<BracesOptions>,
    env: Env,
    step: Option<StepVal>,
    limit_step: Option<StepVal>,
) -> (Options, TransformGuard) {
    let mut out = Options::default();
    // `step` arrives pre-converted (see opt_step): the struct no longer
    // carries it — its number-or-string type cannot express function /
    // Symbol / BigInt steps (F5). `step` is the FILL step (own-only);
    // `limit_step` is the `exceedsLimit` step (property access —
    // inherited counts). (F6 revised.)
    out.step = step;
    out.limit_step = limit_step;
    let mut raw: Option<(napi::sys::napi_env, napi::sys::napi_value)> = None;
    let Some(o) = o else {
        return (out, TransformGuard::new(None));
    };
    out.max_length = o.max_length;
    out.expand = o.expand.unwrap_or(false);
    out.nodupes = o.nodupes.unwrap_or(false);
    out.noempty = o.noempty.unwrap_or(false);
    out.range_limit = match o.range_limit {
        Some(Either::A(n)) => RangeLimit::Num(n),
        Some(Either::B(false)) => RangeLimit::Disabled,
        Some(Either::B(true)) => RangeLimit::Num(1.0), // JS: `>= true` coerces to 1
        None => RangeLimit::default(),
    };
    out.keep_escaping = o.keep_escaping.unwrap_or(false);
    out.keep_quotes = o.keep_quotes.unwrap_or(false);
    out.escape_invalid = o.escape_invalid.unwrap_or(false);
    out.capture = o.capture;
    out.wrap = o.wrap;
    out.shorthand = o.shorthand;
    out.strict_zeros = o.strict_zeros;
    out.relax_zeros = o.relax_zeros;
    if o.transform_invalid {
        out.transform = Some(invalid_transform());
    } else if let Some(t) = o.transform {
        out.transform = Some(match t {
            Either::A(tag) => match tag.as_str() {
                "double" => Transform::Double,
                "alphaFoo" => Transform::AlphaFoo,
                "prefixN" => Transform::PrefixN,
                // Unknown string tags are NOT mapped to a corpus tag
                // anymore (G1): the reference fails lazily with
                // `TypeError: format is not a function` when filled.
                _ => invalid_transform(),
            },
            Either::B(func) => {
                let raw_env = env.raw();
                let raw_func = unsafe { func.raw() };
                let _ = &func;
                raw = Some((raw_env, raw_func));
                Transform::Custom(Arc::new(|v: f64, i: usize| call_js_transform(v, i)))
            }
        });
    }
    (out, TransformGuard::new(raw))
}

/// A JS string created directly from the core's UTF-16 units — skips the
/// UTF-8 intermediate that `String` conversion would incur per element.
pub struct U16String(pub Vec<u16>);

impl TypeName for U16String {
    fn type_name() -> &'static str {
        "String"
    }

    fn value_type() -> ValueType {
        ValueType::String
    }
}

impl ValidateNapiValue for U16String {}

impl ToNapiValue for U16String {
    unsafe fn to_napi_value(
        env: napi::sys::napi_env,
        val: Self,
    ) -> Result<napi::sys::napi_value> {
        let mut ptr = std::ptr::null_mut();
        check_status!(
            napi::sys::napi_create_string_utf16(env, val.0.as_ptr(), val.0.len(), &mut ptr),
            "Failed to convert UTF-16 units into a JS string"
        )?;
        Ok(ptr)
    }
}

impl FromNapiValue for U16String {
    unsafe fn from_napi_value(
        env: napi::sys::napi_env,
        napi_val: napi::sys::napi_value,
    ) -> Result<Self> {
        // G12 input path: read UTF-16 units directly with
        // `napi_get_value_string_utf16` — no UTF-8 transcode, so lone
        // surrogates arrive as units instead of U+FFFD. (The core's
        // public entrypoints still take `&str`, so the units are lossy
        // converted at the call site until core gains `&[u16]`
        // entrypoints — see `lossy()`.)
        let mut len = 0usize;
        check_status!(
            napi::sys::napi_get_value_string_utf16(
                env,
                napi_val,
                std::ptr::null_mut(),
                0,
                &mut len
            ),
            "Failed to read a JS string as UTF-16 units"
        )?;
        let mut buf = vec![0u16; len + 1];
        let mut written = 0usize;
        check_status!(
            napi::sys::napi_get_value_string_utf16(
                env,
                napi_val,
                buf.as_mut_ptr(),
                len + 1,
                &mut written
            ),
            "Failed to read a JS string as UTF-16 units"
        )?;
        buf.truncate(written);
        Ok(U16String(buf))
    }
}

/// Rust `String` APIs only accept valid UTF-8: lone surrogates become
/// U+FFFD here. The core has no public `&[u16]` entrypoints yet, so this
/// is the documented residual input divergence (the output side already
/// preserves lone surrogates end-to-end via units).
fn lossy(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// Strict `=== true` for one boolean option: the reference checks these
/// with `=== true` (or `!== true`), so `1` / `'x'` behave as absent —
/// never as `true`, and never as an N-API type error. A missing key
/// (including an inherited-only key — `get_property_names` enumerates
/// inherited enumerable keys) reads as `undefined` and is skipped by the
/// caller.
fn opt_bool_strict(obj: &JsObject, env: Env, key: &str) -> Result<Option<bool>> {
    let v: JsUnknown = obj.get_named_property(key)?;
    match v.get_type()? {
        ValueType::Undefined => Ok(None),
        ValueType::Boolean => {
            // Already a boolean: read it directly instead of going
            // through `ToBoolean` (`coerce_to_bool`), which is a V8 call
            // per field — this is the hot path for `{expand: true}` etc.
            let mut b = false;
            check_status!(
                unsafe { napi::sys::napi_get_value_bool(env.raw(), v.raw(), &mut b) },
                "Failed to read a boolean option"
            )?;
            Ok(Some(b))
        }
        _ => Ok(Some(false)),
    }
}

/// `keepEscaping` is the one truthy option: the reference parses it with
/// `options.keepEscaping ? ... : ...`, so `1` / `'x'` keep escaping.
fn opt_bool_truthy(obj: &JsObject, env: Env, key: &str) -> Result<Option<bool>> {
    let v: JsUnknown = obj.get_named_property(key)?;
    if matches!(v.get_type()?, ValueType::Undefined) {
        return Ok(None);
    }
    if matches!(v.get_type()?, ValueType::Boolean) {
        let mut b = false;
        check_status!(
            unsafe { napi::sys::napi_get_value_bool(env.raw(), v.raw(), &mut b) },
            "Failed to read a boolean option"
        )?;
        return Ok(Some(b));
    }
    Ok(Some(v.coerce_to_bool()?.get_value()?))
}

/// `rangeLimit`: `undefined` → default (1000); `null` → `Num(0.0)` so the
/// reference's `RangeError` surfaces (`(max-min)/step >= null` is true
/// for every non-empty range); `false` → disabled; `true` → `Num(1.0)`;
/// anything else → `ToNumber` (`'x'` → `NaN`, i.e. no limit hit).
fn opt_range_limit(obj: &JsObject, env: Env) -> Result<Option<Either<f64, bool>>> {
    let v: JsUnknown = obj.get_named_property("rangeLimit")?;
    match v.get_type()? {
        ValueType::Undefined => Ok(None),
        ValueType::Null => Ok(Some(Either::A(0.0))),
        ValueType::Boolean => Ok(Some(Either::B(v.coerce_to_bool()?.get_value()?))),
        // `coerce_to_number` throws for BigInt (verified live:
        // `rangeLimit: 10n`); the reference's `Number(10n)` converts.
        ValueType::BigInt => Ok(Some(Either::A(unsafe {
            js_to_number(env.raw(), v.raw())?
        }))),
        _ => Ok(Some(Either::A(v.coerce_to_number()?.get_double()?))),
    }
}

/// `transform`: a function is passed through; a string is a corpus tag
/// (or an unknown tag → lazy `TypeError`); falsy values (`null`, `false`,
/// `0`, `''`) mean "no transform" (the reference's `||` default);
/// truthy non-function values fail lazily like an unknown string tag.
fn opt_transform(
    obj: &JsObject,
) -> Result<(Option<Either<String, JsFunction>>, bool)> {
    let v: JsUnknown = obj.get_named_property("transform")?;
    match v.get_type()? {
        ValueType::Undefined | ValueType::Null => Ok((None, false)),
        ValueType::Function => {
            let f: JsFunction = obj.get_named_property("transform")?;
            Ok((Some(Either::B(f)), false))
        }
        ValueType::String => {
            let s: String = obj.get_named_property("transform")?;
            if s.is_empty() {
                Ok((None, false))
            } else {
                Ok((Some(Either::A(s)), false))
            }
        }
        _ => {
            let truthy = v.coerce_to_bool()?.get_value()?;
            Ok((None, truthy))
        }
    }
}

/// `maxLength`: the reference only honours a NUMBER
/// (`typeof maxLength === 'number'`); anything else is ignored (F5 —
/// the old typed read raised an N-API type error for `'5'` / `false`).
fn opt_max_length(obj: &JsObject) -> Result<Option<f64>> {
    let v: JsUnknown = obj.get_named_property("maxLength")?;
    match v.get_type()? {
        ValueType::Number => Ok(Some(v.coerce_to_number()?.get_double()?)),
        _ => Ok(None),
    }
}

/// `step`: the reference coerces with `Number()` / `ToNumeric`
/// semantics in `fill-range` / `exceedsLimit` (F5). Numbers and numeric
/// strings flow through; a function is `Invalid` (fill returns `[]`);
/// a Symbol or BigInt is kept as a marker so the core throws exactly
/// where the reference coerces it; an object is coerced via `ToNumber`,
/// except a `valueOf` returning a BigInt/Symbol is kept as a marker
/// (the reference's `+obj` uses `ToNumeric`, which throws for those);
/// booleans are 1/0; null is 0; undefined is unset.
fn opt_step(obj: &JsObject, env: Env) -> Result<Option<StepVal>> {
    let v: JsUnknown = obj.get_named_property("step")?;
    match v.get_type()? {
        ValueType::Undefined => Ok(None),
        ValueType::Null => Ok(Some(StepVal::Num(0.0))),
        ValueType::Boolean => Ok(Some(StepVal::Num(
            if v.coerce_to_bool()?.get_value()? {
                1.0
            } else {
                0.0
            },
        ))),
        ValueType::Number => Ok(Some(StepVal::Num(
            v.coerce_to_number()?.get_double()?,
        ))),
        ValueType::String => {
            let s: String = obj.get_named_property("step")?;
            Ok(Some(StepVal::Str(s.encode_utf16().collect())))
        }
        ValueType::Function => Ok(Some(StepVal::Invalid)),
        ValueType::Symbol => Ok(Some(StepVal::Symbol)),
        ValueType::BigInt => Ok(Some(StepVal::BigInt(
            // `coerce_to_number` throws for BigInt (verified live);
            // `Number(10n)` converts. (F5)
            unsafe { js_to_number(env.raw(), v.raw())? },
        ))),
        ValueType::Object => {
            // `ToNumeric` calls `valueOf` (then `toString`): a BigInt or
            // Symbol result throws in the reference's `isNumber`, so
            // keep it as a marker instead of the coerced number. A
            // `valueOf` that throws propagates its own exception.
            // (Calling `valueOf` here and again inside the coerce below
            // is the only observable cost, and only for side-effecting
            // `valueOf`s.)
            let raw_env = env.raw();
            // The STEP value (`v`), not the options object (`obj`):
            // inspecting `obj.valueOf` would call
            // `Object.prototype.valueOf` on the options object and
            // never see the step's own `valueOf`. (F5 — found by the
            // `{a..e..2}` + `{valueOf: () => Symbol()}` probe.)
            let raw_obj = unsafe { v.raw() };
            unsafe {
                let mut value_of: napi::sys::napi_value = std::ptr::null_mut();
                if let Ok(cname) = CString::new("valueOf") {
                    if napi::sys::napi_get_named_property(
                        raw_env,
                        raw_obj,
                        cname.as_ptr(),
                        &mut value_of,
                    ) == napi::sys::Status::napi_ok
                    {
                        let mut ty: napi::sys::napi_valuetype = 0;
                        if napi::sys::napi_typeof(raw_env, value_of, &mut ty)
                            == napi::sys::Status::napi_ok
                            && ty == napi::sys::ValueType::napi_function
                        {
                            let mut result: napi::sys::napi_value =
                                std::ptr::null_mut();
                            let status = napi::sys::napi_call_function(
                                raw_env,
                                raw_obj,
                                value_of,
                                0,
                                std::ptr::null_mut(),
                                &mut result,
                            );
                            if status != napi::sys::Status::napi_ok {
                                let mut exc: napi::sys::napi_value =
                                    std::ptr::null_mut();
                                let st = napi::sys::napi_get_and_clear_last_exception(
                                    raw_env, &mut exc,
                                );
                                if st == napi::sys::Status::napi_ok && !exc.is_null() {
                                    // A non-`Error` `valueOf` throw is
                                    // re-thrown raw (F7 follow-up).
                                    return Err(throw_captured(raw_env, exc));
                                }
                                return Err(Error::from_reason(
                                    "TypeError: step valueOf threw an exception",
                                ));
                            }
                            let mut rty: napi::sys::napi_valuetype = 0;
                            if napi::sys::napi_typeof(raw_env, result, &mut rty)
                                == napi::sys::Status::napi_ok
                            {
                                if rty == napi::sys::ValueType::napi_bigint {
                                    // `napi_coerce_to_number` throws for
                                    // BigInt (verified live); `Number(10n)`
                                    // converts. (F5)
                                    return Ok(Some(StepVal::BigInt(
                                        js_to_number(raw_env, result)?,
                                    )));
                                } else if rty == napi::sys::ValueType::napi_symbol {
                                    return Ok(Some(StepVal::Symbol));
                                }
                            }
                        }
                    }
                }
            }
            // Any other object: plain `ToNumber` (plain `{}` → NaN →
            // step 1; `[2]` → 2; `new Number(2)` → 2). A `valueOf`
            // returning a Symbol makes this fail with the JS TypeError
            // — which is the reference's behaviour too.
            Ok(Some(StepVal::Num(
                v.coerce_to_number()?.get_double()?,
            )))
        }
        _ => Ok(None),
    }
}

/// `Object.prototype.hasOwnProperty` via N-API: napi-rs 2.x exposes no
/// `has_own_property` on `JsObject`, so the raw call is used (F6).
fn has_own(obj: &JsObject, env: Env, key: &str) -> Result<bool> {
    unsafe {
        let mut key_val: napi::sys::napi_value = std::ptr::null_mut();
        check_status!(
            napi::sys::napi_create_string_utf8(
                env.raw(),
                key.as_ptr() as *const std::os::raw::c_char,
                key.len(),
                &mut key_val
            ),
            "Failed to create property key"
        )?;
        let mut result = false;
        check_status!(
            napi::sys::napi_has_own_property(env.raw(), obj.raw(), key_val, &mut result),
            "Failed to check own property"
        )?;
        Ok(result)
    }
}

/// `options.expand === true` by plain property access (inherited
/// honoured), exactly like the reference's `create.js` branch test.
/// `create` / `braces_fn` choose the expand or the compile path — and
/// therefore the options mode — on this before converting options.
/// Fill keys: the options `fill-range` receives through a spread.
/// `expand.js` calls `fill(...args, options)`, and `fill` opens with
/// `opts = { ...options }` — a spread copies only OWN ENUMERABLE keys.
/// `compile.js` spreads them first (`{...options, wrap: false,
/// toRegex: true, strictZeros: true}`), so the same rule holds there.
/// A spread drops inherited keys in BOTH modes, so in BOTH modes these
/// are read only when own (F6 revised — the earlier "expand honours
/// inherited fill keys" conclusion was wrong: `expand('{1..5}',
/// Object.create({ step: 2 }))` returns all five values in the
/// reference, and an inherited `transform` is never called).
/// Parse/dispatch keys (`maxLength`, `expand`, `nodupes`, `noempty`,
/// `rangeLimit`, `keepEscaping`, `keepQuotes`, `escapeInvalid`) are
/// always read by plain property access — the reference reads them
/// that way in every entrypoint, inherited included.
/// `step` is special: `exceedsLimit` reads `options.step` by direct
/// property access in `expand.js`, so an inherited step DOES count
/// there (as the step for 2-arg ranges, the limit for 3-arg ranges) —
/// it is read for `limit_step` unconditionally, and for the fill step
/// only when own.
const FILL_KEYS: [&str; 7] = [
    "transform",
    "step",
    "capture",
    "wrap",
    "shorthand",
    "strictZeros",
    "relaxZeros",
];

/// Options conversion.
///
/// Reads each known key directly with `get_named_property` (a plain JS
/// property read, so inherited properties are honoured — G17). Unknown
/// keys — and `quantifiers`, a dead option in braces v3.0.3 — are never
/// read.
/// NOTE (perf): reading every option field costs ~3µs per call — more
/// than a tiny expand itself — because each field is a separate N-API
/// property read. So only the fields actually present are converted:
/// the object's keys are enumerated once (`napi_get_property_names`
/// includes inherited ENUMERABLE keys, so inherited DISPATCH options
/// are honoured even when own keys are present — the old "Known corner"
/// comment was wrong) and only those keys are read. The exception is an
/// object with NO enumerable keys: its options can only be
/// non-enumerable (own or inherited, e.g. `Object.create` with a
/// `defineProperty`'d option), so every field is read by property
/// access, which follows the chain. The wrapper (`napi/index.js`,
/// `nopts`) short-circuits empty plain objects to `undefined` before
/// they reach here, where the check is nearly free — so the common
/// no-options/`{}` path never pays this.
/// FILL KEYS (F6 revised): the reference's `fill-range` spread drops
/// inherited (and non-enumerable) fill keys in BOTH modes, so fill keys
/// are read only when own — in the enumerated loop and in the no-keys
/// fallback alike. The one exception is `step`'s `limit_step` half:
/// `exceedsLimit` reads `options.step` by direct property access, so
/// an inherited step still counts there, and it is read
/// unconditionally; only the fill half is own-gated. Dispatch keys are
/// always read by property access, exactly like the reference.
fn opts_arg(obj: Option<JsObject>, env: Env) -> Result<(Options, TransformGuard)> {
    let Some(obj) = obj else {
        return Ok((Options::default(), TransformGuard::new(None)));
    };
    let mut bo = BracesOptions {
        max_length: None,
        expand: None,
        nodupes: None,
        noempty: None,
        range_limit: None,
        transform: None,
        transform_invalid: false,
        keep_escaping: None,
        keep_quotes: None,
        escape_invalid: None,
        quantifiers: None,
        capture: None,
        wrap: None,
        shorthand: None,
        strict_zeros: None,
        relax_zeros: None,
    };
    // `step` is read separately (see `opt_step`) — the struct cannot
    // express function / Symbol / BigInt steps. It is split in two:
    // `step_val` is the fill step (own-only — the reference's spread
    // drops inherited steps before `fill` sees them) and
    // `limit_step_val` is the `exceedsLimit` step (property access —
    // an inherited step counts there). (F6 revised.)
    let mut step_val: Option<StepVal> = None;
    let mut limit_step_val: Option<StepVal> = None;
    // `fill_allowed` is false in the no-enumerable-keys fallback: there
    // every key is non-enumerable by construction, so no fill key can be
    // own-enumerable and the reference's spread drops them all — while
    // `has_own` cannot tell enumerable from non-enumerable, so it must
    // not be consulted there. (F6 revised.)
    let mut read = |key: &str, fill_allowed: bool| -> Result<()> {
        // A fill key that is not an OWN ENUMERABLE property is invisible
        // to the reference's spread — skip it. `step` is handled below:
        // its `limit_step` half is read unconditionally.
        if FILL_KEYS.contains(&key)
            && key != "step"
            && (!fill_allowed || !has_own(&obj, env, key)?)
        {
            return Ok(());
        }
        match key {
            "maxLength" => bo.max_length = opt_max_length(&obj)?,
            "expand" => bo.expand = opt_bool_strict(&obj, env, "expand")?,
            "nodupes" => bo.nodupes = opt_bool_strict(&obj, env, "nodupes")?,
            "noempty" => bo.noempty = opt_bool_strict(&obj, env, "noempty")?,
            "rangeLimit" => bo.range_limit = opt_range_limit(&obj, env)?,
            "transform" => {
                let (t, invalid) = opt_transform(&obj)?;
                bo.transform = t;
                bo.transform_invalid = invalid;
            }
            "keepEscaping" => bo.keep_escaping = opt_bool_truthy(&obj, env, "keepEscaping")?,
            "keepQuotes" => bo.keep_quotes = opt_bool_strict(&obj, env, "keepQuotes")?,
            "escapeInvalid" => bo.escape_invalid = opt_bool_strict(&obj, env, "escapeInvalid")?,
            "step" => {
                // Property access: an inherited step counts for
                // `exceedsLimit`. The fill half counts only when own
                // AND enumerable (the spread's rule).
                limit_step_val = opt_step(&obj, env)?;
                if fill_allowed && has_own(&obj, env, "step")? {
                    step_val = limit_step_val.clone();
                }
            }
            "capture" => bo.capture = opt_bool_strict(&obj, env, "capture")?,
            "wrap" => bo.wrap = opt_bool_strict(&obj, env, "wrap")?,
            "shorthand" => bo.shorthand = opt_bool_strict(&obj, env, "shorthand")?,
            "strictZeros" => bo.strict_zeros = opt_bool_strict(&obj, env, "strictZeros")?,
            "relaxZeros" => bo.relax_zeros = opt_bool_strict(&obj, env, "relaxZeros")?,
            _ => {}
        }
        Ok(())
    };
    // All known option keys (quantifiers is dead — never read).
    const KNOWN: [&str; 15] = [
        "maxLength",
        "expand",
        "nodupes",
        "noempty",
        "rangeLimit",
        "transform",
        "keepEscaping",
        "keepQuotes",
        "escapeInvalid",
        "step",
        "capture",
        "wrap",
        "shorthand",
        "strictZeros",
        "relaxZeros",
    ];
    let keys = obj.get_property_names()?;
    let n = keys.get_array_length()?;
    if n == 0 {
        // No enumerable keys at all: options can only be non-enumerable
        // — read them all by property access. Fill keys are still
        // skipped: none of them is enumerable here, so the reference's
        // spread drops them all. The one exception is `step`'s
        // `limit_step` half: `exceedsLimit` reads `options.step` by
        // direct property access, so a non-enumerable step still counts
        // there — but its fill half stays unset, because `has_own`
        // cannot tell enumerable from non-enumerable and a
        // non-enumerable own step must NOT reach `fill`.
        for key in KNOWN {
            read(key, false)?;
        }
    } else {
        for i in 0..n {
            let raw: JsUnknown = keys.get_element(i)?;
            if raw.get_type()? != ValueType::String {
                continue;
            }
            let key: JsString = keys.get_element(i)?;
            let utf8 = key.into_utf8()?;
            read(utf8.as_str()?, true)?;
        }
    }
    Ok(to_core_options(Some(bo), env, step_val, limit_step_val))
}

/// Panic boundary (G19): turn a Rust panic anywhere inside an entrypoint
/// into a JS `Error` instead of aborting the Node process (napi-rs does
/// NOT catch panics — see the root `Cargo.toml` comment). A transform
/// error recorded before the panic wins: the reference throws the
/// transform error first.
fn guard<F, T>(f: F) -> Result<T>
where
    F: FnOnce() -> Result<T>,
{
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(payload) => {
            if let Some(e) = take_transform_error() {
                return Err(e);
            }
            let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = payload.downcast_ref::<String>() {
                s.clone()
            } else {
                "unknown panic".to_string()
            };
            Err(Error::from_reason(format!(
                "braces-rs: internal error: {msg}"
            )))
        }
    }
}

#[napi]
pub fn expand(
    pattern: U16String,
    options: Option<JsObject>,
    env: Env,
) -> Result<U16String> {
    guard(|| {
        let (opts, _guard) = opts_arg(options, env)?;
        let r = api::expand_wire(&lossy(&pattern.0), &opts).map(U16String);
        if let Some(e) = take_transform_error() {
            return Err(e);
        }
        r.map_err(err)
    })
}

#[napi]
pub fn expand_many(
    patterns: Vec<U16String>,
    options: Option<JsObject>,
    env: Env,
) -> Result<PackedBatch> {
    guard(|| {
        let (opts, _guard) = opts_arg(options, env)?;
        let patterns: Vec<String> = patterns.iter().map(|p| lossy(&p.0)).collect();
        let r = api::expand_many_units(&patterns, &opts)
            .map_err(err)
            .and_then(pack_batch);
        if let Some(e) = take_transform_error() {
            return Err(e);
        }
        r
    })
}

#[napi]
pub fn compile(
    pattern: U16String,
    options: Option<JsObject>,
    env: Env,
) -> Result<U16String> {
    guard(|| {
        let (opts, _guard) = opts_arg(options, env)?;
        let r = api::compile_units(&lossy(&pattern.0), &opts).map(U16String);
        if let Some(e) = take_transform_error() {
            return Err(e);
        }
        r.map_err(err)
    })
}

#[napi]
pub fn create(
    pattern: U16String,
    options: Option<JsObject>,
    env: Env,
) -> Result<Either<PackedStrings, U16String>> {
    guard(|| {
        let (opts, _guard) = opts_arg(options, env)?;
        let r = api::create_units(&CoreValue::Str(lossy(&pattern.0)), &opts)
            .map_err(err)
            .and_then(|c| match c {
                api::CreateUnits::Expanded(v) => pack_strings(v).map(Either::A),
                api::CreateUnits::Compiled(u) => Ok(Either::B(U16String(u))),
            });
        if let Some(e) = take_transform_error() {
            return Err(e);
        }
        r
    })
}

#[napi]
pub fn braces_fn(
    input: Either<U16String, Vec<U16String>>,
    options: Option<JsObject>,
    env: Env,
) -> Result<U16String> {
    guard(|| {
        let (opts, _guard) = opts_arg(options, env)?;
        // String input in expand mode takes the rope path (same condition
        // braces_units itself uses to route to expand_units: non-empty,
        // >= 3 UTF-16 units); everything else uses the materialised path.
        if let Either::A(s) = &input {
            if opts.expand && !s.0.is_empty() && s.0.len() >= 3 {
                let r = api::expand_wire(&lossy(&s.0), &opts).map(U16String);
                if let Some(e) = take_transform_error() {
                    return Err(e);
                }
                return r.map_err(err);
            }
        }
        let input = match input {
            Either::A(s) => api::Input::Str(lossy(&s.0)),
            Either::B(v) => api::Input::Arr(v.iter().map(|p| lossy(&p.0)).collect()),
        };
        let r = api::braces_units(&input, &opts)
            .map_err(err)
            .and_then(pack_str);
        if let Some(e) = take_transform_error() {
            return Err(e);
        }
        r
    })
}

/// Deserialize a JS AST object (the shape produced by `parse`) into a core
/// `Ast`, rebuilding parent/prev links.
///
/// CVE-2026-93687 (G10): iterative over an explicit heap stack — zero
/// recursion. The old recursive converter overflowed 512KB–2MB stacks on
/// `chain(4999)` / cyclic JS ASTs long before its depth check could fire;
/// the heap stack plus the same `MAX_AST_DEPTH` check (a cyclic object
/// gains one depth per lap, so it errors at depth 10,001) surfaces the
/// typed `RangeError` on every stack size. Allocation stays pre-order
/// (parent, then children in order) exactly like the recursive version,
/// and `prev` is rebuilt from the parent's children list, which is
/// appended to in visit order.
fn ast_from_object(obj: JsObject) -> Result<Ast> {
    let mut ast = Ast {
        nodes: Vec::new(),
        root: 0,
        input: Vec::new(),
    };
    let mut root_id: Option<usize> = None;
    // (object, parent id, depth); children are pushed in reverse so they
    // are popped — and allocated — in source order.
    let mut stack: Vec<(JsObject, Option<usize>, usize)> = vec![(obj, None, 0)];
    while let Some((obj, parent, depth)) = stack.pop() {
        // CVE-2026-93687: the converter itself used to recurse, so bound
        // it the same way the core walkers are — a typed RangeError,
        // never a native stack overflow.
        if depth > braces_core::ast::MAX_AST_DEPTH {
            return Err(err(BracesError::DepthLimit));
        }
        let ty_s: String = obj.get_named_property("type")?;
        let ty = match ty_s.as_str() {
            "root" => NodeType::Root,
            "bos" => NodeType::Bos,
            "eos" => NodeType::Eos,
            "text" => NodeType::Text,
            "dot" => NodeType::Dot,
            "range" => NodeType::Range,
            "open" => NodeType::Open,
            "close" => NodeType::Close,
            "comma" => NodeType::Comma,
            "brace" => NodeType::Brace,
            "paren" => NodeType::Paren,
            other => {
                return Err(Error::from_reason(format!(
                    "braces-rs: unknown AST node type {other:?}"
                )))
            }
        };
        let mut node = Node::new(ty);
        if let Some(v) = obj.get_named_property::<Option<String>>("value")? {
            node.value = Some(v.encode_utf16().collect());
        }
        node.dollar = obj.get_named_property::<Option<bool>>("dollar")?.unwrap_or(false);
        node.depth = obj.get_named_property::<Option<u32>>("depth")?.unwrap_or(0);
        node.commas = obj.get_named_property::<Option<u32>>("commas")?.unwrap_or(0);
        node.ranges = obj.get_named_property::<Option<u32>>("ranges")?.unwrap_or(0);
        node.invalid = obj.get_named_property::<Option<bool>>("invalid")?;
        node.is_open = obj.get_named_property::<Option<bool>>("isOpen")?.unwrap_or(false);
        node.is_close = obj.get_named_property::<Option<bool>>("isClose")?.unwrap_or(false);
        node.open = obj.get_named_property::<Option<bool>>("open")?.unwrap_or(false);
        node.close = obj.get_named_property::<Option<bool>>("close")?.unwrap_or(false);
        node.parent = parent;
        // Previous sibling = last child already appended to the parent
        // (children are popped in source order).
        node.prev = parent.and_then(|p| ast.nodes[p].children.last().copied());
        let id = ast.alloc(node);
        match parent {
            Some(p) => ast.node_mut(p).children.push(id),
            None => root_id = Some(id),
        }
        if let Some(kids) = obj.get_named_property::<Option<JsObject>>("nodes")? {
            let len = kids.get_array_length()?;
            for i in (0..len).rev() {
                let child_obj: JsObject = kids.get_element(i)?;
                stack.push((child_obj, Some(id), depth + 1));
            }
        }
    }
    ast.root = root_id.expect("ast_from_object: root node visited");
    Ok(ast)
}

/// Serialize a core `Ast` into the sanitized JS object shape (same keys the
/// conformance corpus records).
///
/// CVE-2026-93687 (G10): iterative — a post-order list is computed with
/// an explicit heap stack (reversed pre-order, so children are built
/// before their parents), then objects are built bottom-up. `MAX_AST_DEPTH`
/// is enforced up front via `check_depth` (which also rejects cyclic
/// ASTs); the traversal itself carries a `visited` guard so it terminates
/// even on a malformed graph.
fn ast_to_object(env: Env, ast: &Ast) -> Result<JsObject> {
    braces_core::ast::check_depth(&ast.nodes, ast.root).map_err(err)?;
    let mut order: Vec<usize> = Vec::with_capacity(ast.nodes.len());
    let mut visited = vec![false; ast.nodes.len()];
    let mut stack: Vec<usize> = vec![ast.root];
    while let Some(id) = stack.pop() {
        if visited[id] {
            return Err(err(BracesError::DepthLimit));
        }
        visited[id] = true;
        order.push(id);
        for &c in ast.node(id).children.iter().rev() {
            stack.push(c);
        }
    }
    let mut built: Vec<Option<JsObject>> = Vec::with_capacity(ast.nodes.len());
    built.resize_with(ast.nodes.len(), || None);
    for &id in order.iter().rev() {
        let n = ast.node(id);
        let mut obj = env.create_object()?;
        obj.set_named_property("type", n.ty.as_str())?;
        if let Some(v) = &n.value {
            obj.set_named_property("value", api::from_units(v))?;
        }
        if n.ty == NodeType::Brace {
            obj.set_named_property("dollar", n.dollar)?;
            obj.set_named_property("depth", n.depth)?;
            obj.set_named_property("commas", n.commas)?;
            obj.set_named_property("ranges", n.ranges)?;
            if let Some(inv) = n.invalid {
                obj.set_named_property("invalid", inv)?;
            }
            obj.set_named_property("open", n.open)?;
            obj.set_named_property("close", n.close)?;
        } else {
            if let Some(inv) = n.invalid {
                obj.set_named_property("invalid", inv)?;
            }
            if n.is_open {
                obj.set_named_property("isOpen", true)?;
            }
            if n.is_close {
                obj.set_named_property("isClose", true)?;
            }
        }
        if n.has_nodes() {
            let mut arr = env.create_array_with_length(n.children.len())?;
            for (i, &c) in n.children.iter().enumerate() {
                let child_obj = built[c]
                    .take()
                    .expect("ast_to_object: child built before parent");
                arr.set_element(i as u32, child_obj)?;
            }
            obj.set_named_property("nodes", arr)?;
        }
        built[id] = Some(obj);
    }
    Ok(built[ast.root]
        .take()
        .expect("ast_to_object: root built"))
}

#[napi]
pub fn parse(pattern: U16String, options: Option<JsObject>, env: Env) -> Result<JsObject> {
    guard(|| {
        let (opts, _guard) = opts_arg(options, env)?;
        let ast = api::parse_str(&lossy(&pattern.0), &opts).map_err(err)?;
        ast_to_object(env, &ast)
    })
}

#[napi]
pub fn expand_ast(
    ast_obj: JsObject,
    options: Option<JsObject>,
    env: Env,
) -> Result<U16String> {
    guard(|| {
        let (opts, _guard) = opts_arg(options, env)?;
        let mut ast = ast_from_object(ast_obj)?;
        let r = api::expand_ast_ropes(&mut ast, &opts)
            .map_err(err)
            .and_then(pack_ropes);
        if let Some(e) = take_transform_error() {
            return Err(e);
        }
        r
    })}

#[napi]
pub fn compile_ast(ast_obj: JsObject, options: Option<JsObject>, env: Env) -> Result<U16String> {
    guard(|| {
        let (opts, _guard) = opts_arg(options, env)?;
        let mut ast = ast_from_object(ast_obj)?;
        let r = api::compile_ast(&mut ast, &opts)
            .map(|s| U16String(s.encode_utf16().collect()));
        if let Some(e) = take_transform_error() {
            return Err(e);
        }
        r.map_err(err)
    })}

#[napi]
pub fn stringify(
    input: Either<U16String, JsObject>,
    options: Option<JsObject>,
    env: Env,
) -> Result<String> {
    guard(|| {
        let (opts, _guard) = opts_arg(options, env)?;
        let r = match input {
            Either::A(s) => api::stringify_str(&lossy(&s.0), &opts).map_err(err),
            Either::B(obj) => {
                let ast = ast_from_object(obj)?;
                api::stringify_ast(&ast, &opts).map_err(err)
            }
        };
        if let Some(e) = take_transform_error() {
            return Err(e);        }
        r
    })
}

#[napi]
pub fn stringify_string(
    pattern: U16String,
    options: Option<JsObject>,
    env: Env,
) -> Result<String> {
    stringify(Either::A(pattern), options, env)
}

/// The wire format's hard limit: offsets are `u32` units, so no packed
/// output may exceed `u32::MAX` items or `u32::MAX` total units.
fn pack_overflow() -> Error {
    Error::from_reason(
        "RangeError: packed output exceeds the maximum supported size (4 GiB of UTF-16 units)",
    )
}

fn pack_header(count: usize, total: usize) -> Result<(u32, u32)> {
    let count = u32::try_from(count).map_err(|_| pack_overflow())?;
    let total = u32::try_from(total).map_err(|_| pack_overflow())?;
    Ok((count, total))
}

/// Bulk string results cross the FFI boundary **packed into one string**:
/// `[count: u32 as 2 chars][end-offsets: count × u32 as 2 chars][data]`.
/// Creating one JS string per element through N-API costs ~130ns/string
/// (measured), and a `{offsets, data}` object costs ~2.4µs of conversion
/// per call — both exceed the JS reference's budget on most patterns. One
/// joined string + `substring` unpacking in the wrapper (~15ns/string)
/// keeps every pattern class competitive; results stay byte-identical.
fn pack_str(items: Vec<Vec<u16>>) -> Result<U16String> {
    let total: usize = items
        .iter()
        .try_fold(0usize, |a, v| a.checked_add(v.len()).ok_or_else(pack_overflow))?;
    let (count, _) = pack_header(items.len(), total)?;
    // Checked reservation (F8): `with_capacity` aborts the process on a
    // huge alloc, bypassing `catch_unwind` — a failed reserve surfaces
    // as a typed RangeError instead.
    let mut buf: Vec<u16> = Vec::new();
    buf.try_reserve_exact(2 + count as usize * 2 + total)
        .map_err(|_| pack_overflow())?;
    buf.push((count & 0xFFFF) as u16);
    buf.push((count >> 16) as u16);
    let mut pos: u32 = 0;
    for it in &items {
        let n = u32::try_from(it.len()).map_err(|_| pack_overflow())?;
        pos = pos.checked_add(n).ok_or_else(pack_overflow)?;
        buf.push((pos & 0xFFFF) as u16);
        buf.push((pos >> 16) as u16);
    }
    for it in items {
        buf.extend_from_slice(&it);
    }
    Ok(U16String(buf))
}
/// Pack output ropes into the same wire format as [`pack_str`], writing
/// each rope's segments straight into the buffer — multi-output
/// expansions skip the per-string Vec<u16> materialisation entirely.
fn pack_ropes(items: Vec<api::Rope>) -> Result<U16String> {
    let total: usize = items
        .iter()
        .try_fold(0usize, |a, r| {
            a.checked_add(r.unit_len()).ok_or_else(pack_overflow)
        })?;
    let (count, _) = pack_header(items.len(), total)?;
    // Checked reservation (F8 — see pack_str).
    let mut buf: Vec<u16> = Vec::new();
    buf.try_reserve_exact(2 + count as usize * 2 + total)
        .map_err(|_| pack_overflow())?;
    buf.push((count & 0xFFFF) as u16);
    buf.push((count >> 16) as u16);
    let mut pos: u32 = 0;
    for it in &items {
        let n = u32::try_from(it.unit_len()).map_err(|_| pack_overflow())?;
        pos = pos.checked_add(n).ok_or_else(pack_overflow)?;
        buf.push((pos & 0xFFFF) as u16);
        buf.push((pos >> 16) as u16);
    }
    api::Rope::write_many(&items, &mut buf);
    Ok(U16String(buf))
}

#[napi(object)]
pub struct PackedStrings {
    pub offsets: Uint32Array,
    pub data: U16String,
}

fn pack_strings(items: Vec<Vec<u16>>) -> Result<PackedStrings> {
    let total: usize = items
        .iter()
        .try_fold(0usize, |a, v| a.checked_add(v.len()).ok_or_else(pack_overflow))?;
    let (count, _) = pack_header(items.len(), total)?;
    // Checked reservation (F8 — see pack_str).
    let mut offsets: Vec<u32> = Vec::new();
    offsets
        .try_reserve_exact(count as usize)
        .map_err(|_| pack_overflow())?;
    let mut data: Vec<u16> = Vec::new();
    data.try_reserve_exact(total).map_err(|_| pack_overflow())?;
    let mut pos: u32 = 0;
    for it in items {
        let n = u32::try_from(it.len()).map_err(|_| pack_overflow())?;
        pos = pos.checked_add(n).ok_or_else(pack_overflow)?;
        offsets.push(pos);
        data.extend_from_slice(&it);
    }
    Ok(PackedStrings {
        offsets: Uint32Array::new(offsets),
        data: U16String(data),
    })
}

/// Batch variant of [`PackedStrings`]: flat offsets for all strings plus
/// cumulative per-row string counts.
#[napi(object)]
pub struct PackedBatch {
    pub offsets: Uint32Array,
    pub row_ends: Uint32Array,
    pub data: U16String,
}

fn pack_batch(rows: Vec<Vec<Vec<u16>>>) -> Result<PackedBatch> {
    // Precompute totals with checked arithmetic, then reserve once:
    // the push loop below can then never grow, and a failed reserve
    // surfaces as a typed RangeError, not an abort (F8).
    let mut total_strings: usize = 0;
    let mut total_units: usize = 0;
    for row in &rows {
        for it in row {
            total_strings = total_strings
                .checked_add(1)
                .ok_or_else(pack_overflow)?;
            total_units = total_units
                .checked_add(it.len())
                .ok_or_else(pack_overflow)?;
        }
    }
    let _ = u32::try_from(total_strings).map_err(|_| pack_overflow())?;
    let _ = u32::try_from(total_units).map_err(|_| pack_overflow())?;
    let _ = u32::try_from(rows.len()).map_err(|_| pack_overflow())?;
    let mut offsets: Vec<u32> = Vec::new();
    offsets
        .try_reserve_exact(total_strings)
        .map_err(|_| pack_overflow())?;
    let mut row_ends: Vec<u32> = Vec::new();
    row_ends
        .try_reserve_exact(rows.len())
        .map_err(|_| pack_overflow())?;
    let mut data: Vec<u16> = Vec::new();
    data.try_reserve_exact(total_units)
        .map_err(|_| pack_overflow())?;
    let mut pos: u32 = 0;
    let mut count: u32 = 0;
    for row in rows {
        for it in row {
            let n = u32::try_from(it.len()).map_err(|_| pack_overflow())?;
            pos = pos.checked_add(n).ok_or_else(pack_overflow)?;
            count = count.checked_add(1).ok_or_else(pack_overflow)?;
            offsets.push(pos);
            data.extend_from_slice(&it);
        }
        row_ends.push(count);
    }
    Ok(PackedBatch {
        offsets: Uint32Array::new(offsets),
        row_ends: Uint32Array::new(row_ends),
        data: U16String(data),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_converts_panic_to_error() {
        let r: Result<i32> = guard(|| panic!("boom-test"));
        let e = r.expect_err("panic must become Err");
        assert!(e.reason.contains("boom-test"), "reason: {}", e.reason);
    }

    #[test]
    fn guard_passes_ok_values_through() {
        assert_eq!(guard(|| Ok::<i32, Error>(7)).unwrap(), 7);
    }

    #[test]
    fn guard_passes_errors_through() {
        let r: Result<i32> = guard(|| Err(Error::from_reason("TypeError: x")));
        assert!(r.is_err());
    }

    #[test]
    fn pack_header_rejects_huge_counts() {
        assert!(pack_header(u32::MAX as usize + 1, 0).is_err());
        assert!(pack_header(0, u32::MAX as usize + 1).is_err());
        assert_eq!(pack_header(3, 10).unwrap(), (3, 10));
    }

    #[test]
    fn pack_str_round_trips_small_inputs() {
        let packed = pack_str(vec![vec![b'a' as u16], vec![b'b' as u16, b'c' as u16]])
            .unwrap()
            .0;
        // [count=2][ends 1,3][a b c]
        assert_eq!(packed, vec![2, 0, 1, 0, 3, 0, b'a' as u16, b'b' as u16, b'c' as u16]);
    }
}
