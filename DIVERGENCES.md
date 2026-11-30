# Divergences from micromatch/braces v3

braces-rs aims for byte-for-byte parity. Under the **exact** napi-wrapper
checker (`tools/check-conformance.js`: JSON value equality, error
name+message equality), 2092/2119 corpus fixtures pass; the 27 remaining
are corpus representation artifacts (§6), not implementation divergences.
The following are the only known intentional or engine-forced divergences.

## 1. Non-string-input error messages (V8-internal strings)

The reference crashes inside V8 with engine-specific messages for
non-string inputs, e.g.:

- `expand(null)` → `TypeError: Cannot set properties of null (setting 'queue')`
- `expand(123)` → `TypeError: Cannot create property 'queue' on number '123'`
- `compile(null)` → `TypeError: Cannot read properties of null (reading 'invalid')`
- `create(null)` → `TypeError: Cannot read properties of null (reading 'length')`
- `expand({})` / `expand(['x'])` → `TypeError: Cannot read properties of undefined (reading 'length')`

**Status:** the hand-written wrapper (`napi/index.js`) reproduces these
messages with the current V8 wording (Node ≥17), so callers on Node 20 see
byte-identical errors. The Rust core itself reports a stable
`TypeError: braces: expected a string or AST, got <kind>` for such inputs;
only the wrapper-level surface guarantees the V8 wording. If a future V8
changes its wording, the wrapper messages will still read as the Node-20
phrasing while the real reference (on that newer Node) would differ.

`parse(non-string)` is not a divergence: the reference itself throws
`TypeError: Expected a string`, and so does braces-rs.

## 2. `transform` calling convention on the napi fast path

In the reference, `options.transform` is a JS function called as
`transform(value, index)` (two arguments — `options` is NOT passed) and
its return value is used verbatim.

braces-rs supports both:

- **JS function** — called back across the FFI boundary. Faithful for
  string and number returns (byte-identical, including `-0`, `NaN`,
  `Infinity`, `1e21`); other return types are coerced with the global
  `String()` (same semantics as JS, including `Symbol` and objects with
  a throwing `toString`); a transform that throws propagates its error
  immediately; re-entrant transforms (calling `braces.*` inside the
  transform) work. One corner differs (§8): a non-string/non-number
  return on a padded range is `String(val)`-padded here, while the
  reference throws `TypeError: input.padStart is not a function`.
- **String tag** (`'double' | 'alphaFoo' | 'prefixN'`) — a native fast
  path used by the conformance corpus; not part of the upstream API.
  Any other truthy non-function transform raises a lazy
  `TypeError: format is not a function` when a range is filled (never
  eagerly — matching the reference); falsy values mean "no transform".

Boolean options are strict `=== true` in the reference (and here),
except `keepEscaping`, which is truthy. One corner differs (§8):
`capture: 1` is strict in the general path but truthy in the
`to-regex-range` single-step branch.

## 3. Error construction cost

The reference allocates a V8 error object with a stack trace for every
thrown error. braces-rs throws real typed JS errors too (RangeError /
SyntaxError / TypeError, reconstructed in the wrapper), so `instanceof`
and `.name` behave identically.

## 4. Bulk-result transport (internal, not observable)

Multi-string results (`expand`, `braces()`, `expandAst`, `expandMany`)
cross the napi boundary packed into a single string —
`[count: u32 as 2 chars][end-offsets: count × u32 as 2 chars][data]` —
which the wrapper unpacks with `String.prototype.substring`. This is a
pure transport optimisation (per-string N-API creation costs ~134ns,
more than the reference's per-element budget): the public API returns
plain `string[]` / `string[][]` exactly as the reference does.

## 5. What is NOT diverged

- 2092 of 2119 corpus fixtures are byte-identical through the napi
  wrapper under **exact** comparison (value JSON equality, error
  name+message equality) — verified by `tools/check-conformance.js`
  (see `tools/conformance-report.md`). The remaining 27 are corpus
  representation artifacts (recorded inputs the generator's `String()`
  encoding cannot express; §6).
- Documented upstream quirks are reproduced faithfully, including:
  `{1..10..3}` with `rangeLimit: 5` NOT throwing (the `exceedsLimit`
  positional-argument quirk), `]` always compiled to `\]`, NBSP/ZWNBSP
  stripping, dollar braces kept literal, trailing-backslash `"undefined"`
  text, `expand('')` → `[]`, ranges with interior escapes not expanding,
  and regex-range's character-class merging in compile output.

## 6. Corpus representation artifacts (27)

The conformance generator recorded 27 calls with non-string inputs but
stored `String(input)` in the fixture's `pattern` field, so no string-arg
implementation can reproduce those recordings. The exact checker
(`tools/check-conformance.js`) classifies each of them with a reason;
`tools/conformance-report.md` lists all 27 individually:

- 18 × non-string inputs to parse/expand/compile — `null`, `undefined`,
  number `123`, boolean `true`, object `{}` (`"[object Object]"`), array
  `['x']` (`"x"`). (The wrapper reproduces the exact V8-worded errors
  when these values are passed as actual non-strings — §1 above.)
- 4 × non-string inputs to `create` — number `0`, `null`.
- 4 × array inputs to the default fn — `["{a,b}","{1..3}"]` (×2),
  `["{a,a}","b{a,a}"]` with dedupe, `[]`.
- 1 × `expand("{1..5000}", {rangeLimit:false})` — generator recorded
  `.length` (5000) instead of the array.

## 7. CVE-2026-93687 depth guard (behavioral note)

The JS reference dies with `RangeError: Maximum call stack size exceeded`
on brace chains at a depth of ~4,999 (empirically verified on the box).
braces-rs completes those same inputs successfully — a safe-direction
difference: ours never crashes, and the reference throws rather than
returning a result, so no caller can depend on the throwing behavior.
ASTs deeper than `MAX_AST_DEPTH = 10_000` (reachable only via
programmatic ASTs, never via string input under the 10,000-char cap) get
a typed `RangeError: Maximum call stack size exceeded` from the core
walkers and the napi AST-object converter, instead of a native stack
overflow. No input the reference handles successfully can hit the guard.
All walkers (parse / expand / compile / stringify / AST conversion) are
iterative on explicit heap stacks, so they cannot overflow the native
stack at any stack size — verified down to 512 KB stacks, including
wide-but-shallow ASTs (depth 2, 100,000 nodes) and cyclic ASTs, which
surface the typed `RangeError` instead of crashing.

## 8. Known residual divergences (found by the 2026-11-30 expert review)

- **Ranges at/above 2^53 with a sub-ULP step (deliberate safety
  divergence).** `{9007199254740992..9007199254740994}` and `{1e23..1e23}`
  hang the reference forever (V8 fatal error) because `a += step` never
  advances in f64 arithmetic. braces-rs detects the stagnation and
  returns the endpoint instead (`["9007199254740992"]`, `["1e+23"]`)
  rather than hanging.
- **Lone UTF-16 surrogates.** The core works in UTF-16 units, so
  surrogates *generated* by a range (`compile`/`expand` of
  `'{\uD7FF..\uE000..2}'`) are preserved byte-identically to the
  reference. But a lone surrogate *in the input string*
  (`expand('\uD800')`) becomes U+FFFD (the Rust `String` boundary is
  lossy), and the AST round-trip `compile(parse(...))` of a
  surrogate-producing range yields U+FFFD per surrogate, while the
  reference (and the direct `compile(string)` path) preserve them.
- **Programmatic AST with a `text` root.** `expand({type: 'text', value:
  'a'})` returns `[]` here; the reference throws a `TypeError`.
- **Padded range + non-string transform return.** The reference throws
  `TypeError: input.padStart is not a function`; braces-rs returns
  `String(val)` padded (the core has no third transform-result variant
  to express "threw inside pad").
- **`capture: 1`.** `compile('{1..2}', {capture: 1})` returns `'(1|2)'`
  here vs `'((1|2))'` in the reference (the `|a-b| == 1` branch is
  truthy in `to-regex-range`, the general branch is strict).
- **`parse().input` is absent by design.** The reference's AST nodes
  carry the input string; braces-rs omits it (adding it would break the
  sanitized-AST conformance corpus, whose parse fixtures carry no
  `input`).
