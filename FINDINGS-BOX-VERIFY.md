# Box verification — braces-rs, 2026-11-30

Verify lane (box `gsai`, clone `/mnt/sdc3/muse/braces-rs`).
Head verified: `ff0884f88ba6221be5fc7e9a7d49ec37d2b37b67`, tree clean at start.
Toolchain: rustc/cargo 1.98.1, Node v20.19.4, 8 CPUs.
JS reference: `/mnt/sdb1/braces-rs/micromatch-braces` (braces 3.0.3).
`bench/bench.js` was NOT run (separate bench lane, quiet window).

## VERDICT: PASS

Full battery green on a fresh portable build (no `RUSTFLAGS`, no
`-C target-cpu=native`). One probe divergence is a documented safety
divergence, not a failure (see G15-expand note below). `.verify-ready`
marker touched.

## 1. Spot-check G1–G22 (fix presence in the box tree)

| Gap | Check | Result |
|-----|-------|--------|
| G1 | `call_js_transform` uses named `ValueType::napi_number`, drop-before-call re-entrancy, exception propagation | PASS |
| G2 | NBSP/ZWNBSP guard in `api.rs` (`c != 0x00A0`, empty-segments handling) | PASS |
| G3 | `parse.rs` `}` handler: non-brace block → `push_text`, depth only decremented on matched brace | PASS |
| G4 | `regex_range.rs` `range_to_pattern`: `stop.get(i).copied()` + `None` arm emitting `[x-undefined]` | PASS |
| G5 | `jsnum.rs:90` `f64::from_str` fast path | PASS |
| G6 | `fill.rs:245` stagnation break (`next == a` → break) | PASS |
| G7/G8 | `api.rs:32` `is_plain_literal` excludes quote chars unless `keep_quotes` | PASS |
| G9/G10 | `expand.rs` iterative `Rope::write_into`/`write_many`, explicit heap `Vec` stacks | PASS |
| G11 | Empty-paren handling covered by `lane_a_gaps` test (behavioural — see battery) | PASS |
| G12 | `api.rs:106` lone-surrogate → U+FFFD documented; napi units path preserves surrogates | PASS |
| G13 | Hand-written `napi/index.d.ts` (4163 B) + `napi/index.d.mts` present | PASS |
| G14 | `bench/results.json` md5 `fb87e6466a80ceae69a22e0ac7b4f309` (matches run-D claim) | PASS |
| G15 | `jsnum.rs:191` `num_to_string` (shortest digits + ECMA notation) | PASS |
| G16 | `fill.rs:225` `step.fract() == 0.0` guard; `fill.rs:495` step-1.5 comment | PASS |
| G17 | `napi/index.js` strict `=== true` booleans; Rust `opts_arg` present-keys iteration | PASS |
| G18 | `bench/bench.js`: `BATCH = 128`, `COLD_N = 20000`, actual-elapsed denominator, `jsMin`/`rsMin`/`jsP50`/`rsP50` | PASS |
| G19 | `lib.rs:674` `std::panic::catch_unwind` guard | PASS |
| G20 | `.github/workflows/tests.yml` (7-triple matrix) + `napi/index.mjs` present | PASS |
| G21 | Docs corrected (README/BENCH/DIVERGENCES/FINDINGS/TIMELINE/conformance-report) — spot-checked | PASS |
| G22 | `napi/index.js:56` `nopts()` short-circuit (7 call sites); `lib.rs:644` `get_property_names`; raw `napi_get_value_bool` (`lib.rs:487,506`) | PASS |
| extra | Zero-padding `has_padding` in `regex_range.rs:56`; `JsString` imported in `lib.rs:33` (stale-build incident fix) | PASS |

No fix was missing. No code was changed. No commits made.

## 2. Build fingerprint (portable release)

- `cargo build --release`, `CARGO_TARGET_DIR=/home/muse/.target/braces-rs-box`, no `RUSTFLAGS` — **exit code 0** (54.76 s, cold target dir).
- `.so`: `/home/muse/.target/braces-rs-box/release/libbraces_napi.so`, **820,952 bytes**, mtime 2026-11-30 08:40 AEDT.
- `.so` sha256: `f349d5f13ea11c4b18c8c9e194804b62c6c4de6f57481847193b0d6625c6c3c9`
- `.node`: `napi/braces-rs.linux-x64-gnu.node` (manual `cp` from `.so` — no `node_modules`/napi-CLI on the box), **820,952 bytes**, mtime 2026-11-30 08:41 AEDT (re-copied after the forced-recompile warnings check), sha256 identical to `.so`, md5 `40c6ad52c240c42f2767a0e3ea19eb76`.
- Reproducibility note: byte size (820,952) and md5 match the run-D merged build exactly — the fresh build is byte-identical to run-D.
- Warnings: forced recompile of both crates (`touch` lib.rs files + rebuild); `grep -i warning` over the full build output returned **zero lines** → **0 warnings**.

## 3. Full battery (actuals)

| Gate | Result |
|------|--------|
| `cargo test --release -p braces-core` | **41 passed, 0 failed** (9 lib + 1 conformance + 7 CVE + 17 lane_a_gaps + 7 multigroup), exit 0 |
| `cargo test --release -p braces-napi --lib` | **5 passed, 0 failed**, exit 0 |
| `tools/check-conformance.js` | **1981 pass / 27 artifact / 0 real-fail / 2008 total**, exit 0 |
| `napi/test-multigroup.js` | **88 assertions, 17 patterns**, exit 0 |
| `napi/test-cve-2026-93687.js` | **62 assertions**, exit 0 (reference chain4999 → `RangeError: Maximum call stack size exceeded`; RS completes, no crash) |
| `napi/test-corpus-artifacts.js` | **71 assertions, 27 cases**, exit 0 |
| `napi/test-adversarial.js` dual-mode | **126 assertions, 111 cases**, exit 0 |
| `napi/test-adversarial.js` standalone | **100 assertions, 98 cases**, exit 0 |
| `tools/check-silence.sh` | **OK**, exit 0 |
| CVE @ `ulimit -s 1024` (1 MB stack) | **OK (62 assertions)**, exit 0 |
| Deep chain @ `ulimit -s 512` (parse/expand/compile/stringify of `'{'×4999+'a'+'}'×4999`) | **OK**, exit 0 (expand returns the 9,999-char literal; stringify len 9,999) |
| ESM smoke `import('./napi/index.mjs')` | **`['a','b']`**, exit 0 |

All 12 gates green, zero failures.

## 4. P0 probes (built `.node` vs JS reference)

| Probe | RS | JS | Verdict |
|-------|----|----|---------|
| G1 transform string returns `expand('{1..3}', {transform: v=>'N'+v})` | `["N1","N2","N3"]` | `["N1","N2","N3"]` | MATCH |
| G2 `expand('\u00A0')` | `[]` | `[]` | MATCH |
| G3 `expand('{{a}...}')` | `["{undefined...}"]` | `["{undefined...}"]` | MATCH |
| G3 `expand('{(a)...}')` | `["{undefined...}"]` | `["{undefined...}"]` | MATCH |
| G4 `compile('{1..1e21}')` | byte-identical incl. `[0-undefined]` classes | same | MATCH |
| G5 `expand('{1e999999999..2}')` | `["{1e999999999..2}"]` in 0.14 ms | `["{1e999999999..2}"]` | MATCH |
| G7 `expand('""')` | `[]` | `[]` | MATCH |
| G7 `expand('"hello"')` | `["hello"]` | `["hello"]` | MATCH |
| G8 `expand('{"",a}')` | `["a"]` | `["a"]` | MATCH |
| G8 `expand('{""}')` | `[""]` | `[""]` | MATCH |
| G15 `compile('{1e23..1e23}')` | `"(1e23)"` | `"(1e23)"` | MATCH |
| G15 `expand('{1e23..1e23}')` | `["1e+23"]` in 0.10 ms | **V8 fatal (SIGTRAP, invalid size error)** — JS loops forever growing the array | DIVERGE (documented safety divergence, see note) |
| G16 `expand('{1..5}', {step: 1.5})` | `["{1..5}"]` | `["{1..5}"]` | MATCH |
| zero-pad `compile('{000..299}')` | `"(00[0-9]\|0[1-9][0-9]\|[12][0-9]{2})"` | same | MATCH |
| zero-pad `expand('{000..003}')` | `["000","001","002","003"]` | same | MATCH |
| G6 `expand('{9007199254740992..9007199254740994}')` | `["9007199254740992"]` in 0.11 ms | **V8 fatal (SIGTRAP)** | DIVERGE (documented, DIVERGENCES.md §8) |

G15-expand note: the G15 fix itself (shortest-digits `num_to_string`,
`1e23` → `"1e+23"`) is confirmed — RS emits exactly the JS-specified
value `"1e+23"`. The JS reference cannot produce it for this range
because its fill loop never terminates (`1e23 + 1 === 1e23`) and V8
dies growing the result array. This is the same stagnation-break
safety divergence as G6 (documented in DIVERGENCES.md §8), not a
regression: RS returns the correct single value instantly instead of
crashing. The compile path for the same input MATCHES byte-identical.

## 5. Box load during the run

- Start (08:37): load 2.76 / 2.45 / 2.26; one heavy neural python process (~81% of 1 core) live throughout, per coordinator context.
- During build (08:40): load 4.03 (8 CPUs).
- Battery end (08:41): load 4.63 / 3.25 / 2.60.
- No bench run was made, so no bench-load contamination.

## 6. Expert consultation

None needed. No test failed, no build error, no uncovered behaviour:
the single probe divergence (G15 expand) is the documented G6-family
stagnation-break divergence, confirmed by the JS reference itself
crashing (V8 fatal) on the same input.

## 7. Files / markers

- This file: `/mnt/sdc3/muse/braces-rs/FINDINGS-BOX-VERIFY.md`
- Marker: `/mnt/sdc3/muse/braces-rs/.verify-ready` (touched — full battery passed with zero failures)
- `.node` built by this lane: `/mnt/sdc3/muse/braces-rs/napi/braces-rs.linux-x64-gnu.node` (820,952 B, sha256 `f349d5f1…c6c3c9`)
- No code changed, no commits made, nothing pushed, no npm publish.
