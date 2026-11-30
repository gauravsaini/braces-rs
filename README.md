# braces-rs

A Rust drop-in replacement for [micromatch/braces](https://github.com/micromatch/braces) v3,
exposing the identical JavaScript API (`expand`, `compile`, `create`,
`stringify`, `parse` + the callable default function) through a
[napi-rs](https://napi.rs) Node binding. The core processes UTF-16 code
units for exact JS string semantics, so outputs match the reference
byte-for-byte except for the small set of documented divergences in
[DIVERGENCES.md](DIVERGENCES.md).

## Installation

```sh
npm install braces-rs
```

## Usage

Drop-in — identical to the original:

```js
const braces = require('braces-rs');

braces.expand('a/{b,c}');            // ['a/b', 'a/c'] (expand mode lists)
braces.compile('{a,b,c}');           // '(a|b|c)'
braces.create('{1..3}');             // '([1-3])' (ranges compile to a character class)
braces.create('{1..3}', { expand: true }); // ['1', '2', '3']
braces('a/{b,c}');                   // ['a/(b|c)'] (default mode compiles)
braces.parse('{a,b}');               // AST node tree
braces.stringify('{a,b}');           // '{a,b}'

// Extra: batch expansion in one FFI call (amortises the crossing on tiny patterns)
braces.expandMany(['{a,b}', '{1..3}']); // [['a', 'b'], ['1', '2', '3']]
```

## API

| fn | input | output |
|----|-------|--------|
| `braces(input, options?)` | string \| string[] | string[] |
| `braces.expand(input, options?)` | string \| AST | string[] |
| `braces.compile(input, options?)` | string \| AST | string (regex-compatible) |
| `braces.create(input, options?)` | string | string \| string[] (with `expand: true`) |
| `braces.parse(input, options?)` | string | AST node |
| `braces.stringify(input, options?)` | string \| AST | string |
| `braces.expandMany(patterns, options?)` | string[] | string[][] (Rust only) |

Errors mirror the reference, including typed classes: `RangeError` for
`rangeLimit` overflows, `SyntaxError` for `maxLength` overflows,
`TypeError` otherwise (`error instanceof RangeError` works).

## Correctness

A 2119-fixture conformance corpus, generated from the live JavaScript
reference, is run three ways:

- `cargo test --release -p braces-core` — the Rust core (conformance
  fixtures, multi-group regression fixtures, unit tests), all green
- `node napi/test-multigroup.js` — the multi-group pattern and 16
  variants byte-identical to the reference (88 assertions)
- `node napi/test-cve-2026-93687.js` — CVE-2026-93687 hardening,
  including small-stack (512 KB–1 MB) and wide-but-shallow AST cases
  (62 assertions)
- `node napi/test-adversarial.js` — 192 adversarial cases (transform,
  wrapper parity, edge inputs) against the reference (394 assertions
  dual-mode, 206 assertions standalone without a reference)
- `node tools/check-conformance.js` — the **exact** JS-level gate:
  2092/2119 fixtures byte-identical through the napi wrapper (value JSON
  equality, error name+message equality); the 27 remaining are corpus
  representation artifacts (generator recorded non-string inputs as
  `String()` text or logged result lengths), each documented in
  [tools/conformance-report.md](tools/conformance-report.md)

The known divergences are documented in [DIVERGENCES.md](DIVERGENCES.md)
(§8 lists the residual ones: 2^53-range safety behaviour, lone-surrogate
handling, `parse().input`, and a few option-coercion corners).

## Testing

Run the whole gate (on the box, where the binding is built):

```sh
# Rust core: conformance + multi-group + unit tests
cargo test --release -p braces-core
# exact napi-wrapper conformance (exit 0 = zero real divergences)
node tools/check-conformance.js
# multi-group byte-identity vs the JS reference
BRACES_REF=<path-to-micromatch-braces> node napi/test-multigroup.js
# corpus-artifact inputs (numbers/null/arrays) vs the JS reference
node napi/test-corpus-artifacts.js
# or the package's own test script (from napi/)
cd napi && npm test
```

## Performance

Rust beats the JS reference on **every pattern of the benchmark
ladder, including the 3030-output multi-group case** — median ops/s over 5 runs, 3 s fixed-duration each,
batched-clock timing, Node 20.19.4, `rustc 1.98.1`, i7-7700, portable
build (no `target-cpu=native`; final run 2026-11-30, after the
2026-11-30 expert-review fixes). The box was under concurrent load
during the run (see BENCH.md load context); medians of 5 reps absorb
most of it, but a genuinely quiet re-bench is still owed before these
numbers are quoted as clean. The thinnest win is `compile flat`
at 1.08x — within noise of parity on a sub-microsecond pattern; the
rest are 1.13x–4.14x. Full table, method, and per-rep spread in
[BENCH.md](BENCH.md); raw numbers in `bench/results.json`
(md5 `fb87e6466a80ceae69a22e0ac7b4f309`).

| pattern | rust ops/s | js ops/s | speedup |
|---------|-----------:|---------:|--------:|
| literal (no braces) | 1,494,482 | 534,431 | 2.80x |
| small list `{a,b,c}` | 995,588 | 240,220 | 4.14x |
| padded range `{001..300}` | 69,475 | 41,818 | 1.66x |
| stepped range `{0..100..10}` | 388,026 | 208,727 | 1.86x |
| alpha range `{a..z}` | 406,901 | 249,918 | 1.63x |
| nested `{a,{b..d},e}` | 215,092 | 133,961 | 1.61x |
| big range `{1..1000}` | 14,316 | 10,807 | 1.32x |
| multi-group `user-{200..300}/project-{a,b,c}-{1..10}` | 5,196 | 2,674 | 1.94x |
| non-flat multi-group | 69,087 | 30,998 | 2.23x |
| expand nodupes | 206,059 | 152,730 | 1.35x |
| compile `{001..300}` | 627,715 | 311,379 | 2.02x |
| compile `{1..10..2}` | 962,677 | 539,798 | 1.78x |
| compile flat `a/{b,c}/d` | 831,008 | 770,173 | 1.08x |
| compile nested | 642,905 | 570,695 | 1.13x |
| compile nested deep | 537,465 | 423,525 | 1.27x |
| default compile | 789,304 | 672,264 | 1.17x |
| default expand | 249,690 | 153,424 | 1.63x |
| expandMany batch-100 | 1,572 | 791 | 1.99x |
| compile cold (uncached) | 303,712 | 109,925 | 2.76x |

The 3030-output multi-group case (`user-{200..300}/project-{a,b,c}-{1..10}`)
runs at 1.94x via the flat-cartesian fast path — per-segment items,
single-item segment coalescing, and a level-by-level write into the
packed output buffer. Full methodology in [BENCH.md](BENCH.md).

Reproduce on the box: `cd bench && node bench.js <path-to-micromatch-braces> <path-to-braces-rs-napi>`.
Core-only bench: `cargo bench -p braces-core`.

## Security

CVE-2026-93687 — deeply nested brace patterns (`'{'×4999 + 'a' + '}'×4999`)
send the JS reference's recursive walkers into `RangeError: Maximum call
stack size exceeded`; a native recursive implementation risks worse (an
uncatchable stack-overflow abort). braces-rs walks iteratively — parse,
expand, compile, stringify, and the AST-object converter all run on
explicit heap stacks, so no input can overflow the native stack at any
stack size (verified down to 512 KB stacks, below the Windows 1 MB
default) — and every walker additionally refuses ASTs deeper than
`MAX_AST_DEPTH = 10,000` with a typed
`RangeError: Maximum call stack size exceeded` instead of overflowing.
The limit sits 2x above the deepest AST any string input can express
under the (reference-faithful) 10,000-char input cap, and 2x above the
depth where the reference dies on this machine — so no input the
reference handles can be rejected by it. Regression tests:
`crates/braces-core/tests/cve_2026_93687.rs` and
`napi/test-cve-2026-93687.js`.

## Architecture

```
crates/braces-core/   pure Rust, zero runtime deps — parse/expand/compile/
                      create/stringify, fill-range + to-regex-range ports
crates/braces-napi/   napi-rs 2.16 (napi4) binding; typed options; StringOrAst dispatch
napi/index.js         hand-written public API — the drop-in surface (never hand-edit binding.js)
bench/bench.js        equivalence gate + ops/s ladder
```

## License

MIT
