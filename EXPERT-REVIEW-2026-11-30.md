# Expert review + gap fixes — braces-rs, 2026-11-30

Coordinator: subagent (parent: main agent). Expert: `agy --model
gemini-4-neon-xhigh --dangerously-skip-permissions`, ~19 min,
64,789-byte raw review.

- Raw expert review: `~/workspace/braces-rs-expert-review-raw.md`
  (314 lines, outside the repo)
- Triage note: `~/workspace/braces-rs-expert-review-triage.md`
- Base head at task start: `f5415da` (sandbox HEAD == origin/master,
  tree clean, verified before the review) — **stale**: the sandbox had
  not fetched since 2026-10-20. The user's line had moved on 2026-10-21
  (author rewrite + prettier + CI/CD mirroring ajv-napi + npm publish
  pipeline + package made public, head `9d82d5c`). The first push was
  rejected as non-fast-forward; the two fix commits were rebased onto
  `9d82d5c` with `git rebase --onto origin/master f5415da` (only the
  agent's own unpushed commits moved — no pushed history rewritten,
  no force-push). Merge resolutions: `bench/results.json` kept the
  run-D file; BENCH.md/README.md kept the run-D numbers (the user's
  changes were prettier-only); `napi/package.json` merged both sides
  (author/publishConfig/`braces` devDep + engines ≥ 18/types/exports/
  neutral description/`typecheck`); the test suites kept my
  explicit-hard-fail + standalone-skip structure plus the user's
  installed-`braces` fallback; my CI workflow was renamed
  `.github/workflows/ci.yml` → `tests.yml` (display name `Tests`) —
  `CI.yml` and `ci.yml` differ only by case and would collide on
  macOS/Windows checkouts. The user's committed `napi/binding.js` /
  `binding.d.ts` are the napi-generated files; G13's fix stands
  (`package.json` `types` points at hand-written `index.d.ts`).

## Expert verdict

**FAIL in all six areas**: (a) conformance, (b) benchmarks,
(c) CVE hardening, (d) code quality/safety, (e) npm readiness,
(f) docs honesty. 21 gaps, G1–G21 (12× P0, 7× P1, 2× P2), plus a
"Perfect Next Steps" ordered fix plan, which was followed exactly
(except where independent probing corrected the prescription —
see G16d, G17, G18 notes below).

Every P0/P1 was reproduced by the coordinator with a probe before
being trusted, or refuted with evidence. Four fix lanes ran in
parallel on the box (`/mnt/sdb1/braces-rs/lanes/{a-core,b-napi,c-cve,d-pack}/`):
A = Rust core, B = N-API bridge + wrapper, C = CVE stack safety,
D = packaging + bench harness. A fifth gap (G22) was found by the
coordinator during verification of the merged tree.

## Gaps table

| Gap | Sev | Claim | Evidence / probe | Status |
|-----|-----|-------|------------------|--------|
| G1 | P0 | transform string returns `["","",""]` | JS `["N1","N2","N3"]` | **Fixed** (Lane B: `call_js_transform` rewrite — correct `napi_valuetype` consts, `String()` coercion, re-entrancy via drop-before-call + RAII guard, exception propagation) |
| G2 | P0 | `expand('\u00A0')` SIGABRT `api.rs:501:49` | reproduced pre-fix | **Fixed** (Lane A) |
| G3 | P0 | `expand('{{a}...}')` SIGABRT `parse.rs:307:71` | reproduced pre-fix | **Fixed** (Lane A) |
| G4 | P0 | `compile('{1..1e21}')` SIGABRT `regex_range.rs:241:18` | reproduced pre-fix | **Fixed** (Lane A) |
| G5 | P0 | `expand('{1e999999999..2}')` hang | coordinator did NOT reproduce via JS (returned fast); Lane A reproduced at Rust level: `expand_str` took 3.341 s materialising a ~1 GB digit string twice | **Fixed** (Lane A: `f64::from_str` fast path → 0 ms) |
| G6 | P0 | `expand('{9007199254740992..9007199254740994}')` hang (>10 s) | reproduced; **JS also hangs** (V8 fatal, exit 133) | **Fixed as deliberate safety divergence** — stagnation break, RS returns `["9007199254740992"]`; documented in DIVERGENCES.md §8 |
| G7 | P0 | quotes kept / `'""'` → `['""']` vs JS `[]` | reproduced pre-fix | **Fixed** (Lane A) |
| G8 | P0 | `{"",a}` → `["","a"]` vs JS `["a"]`; `{""}` → `["{}"]` vs JS `[""]` | reproduced pre-fix | **Fixed** (Lane A) |
| G9 | P0 | wide-shallow Rope SIGSEGV / O(N²) | Lane C reproduced first: N=15k @1 MB SIGSEGV; N=80k `nodupes:true` @8 MB SIGSEGV | **Fixed** (Lane C: iterative `Rope::write_into`/`write_many`; timing 22/80/219 ms → 15/46/86/508 ms, linear) |
| G10 | P0 | small stacks SIGSEGV (expand@1M, expand@2M, compile@1M, parse@512k, chain(4999)) | reproduced pre-fix (rc=139) | **Fixed** (Lane C: iterative walkers; chain(4999) OK at 512 KB, CVE suite OK at 1 MB) |
| G11 | P0 | `expand({type:'paren',nodes:[]})` SIGABRT `expand.rs:457` | reproduced pre-fix (via wrapper) | **Crash fixed; residual documented** — text-root now `[]` vs JS TypeError (DIVERGENCES.md §8) |
| G12 | P0 | `compile(parse('{\uD7FF..\uE000..2}'))` SIGABRT LoneSurrogate `api.rs:110` | reproduced pre-fix (via wrapper) | **Crash fixed; residual documented** — string-input paths byte-identical; AST round-trip yields U+FFFD vs JS preserved surrogate (DIVERGENCES.md §8; core needs `&[u16]` entrypoints) |
| G13 | P1 | broken `binding.d.ts` types | accepted on inspection | **Fixed** (Lane D: hand-written `napi/index.d.ts` + `index.d.mts`, `index.d.mts` ESM verified) |
| G14 | P1 | `bench/results.json` md5 `240845b6…` ≠ BENCH.md claim `f32a1128…`; schema `{"meta":{}}` ≠ what `bench/bench.js` writes | reproduced pre-fix | **Fixed** (Lane D: harness rewritten; run-D `results.json` md5 `fb87e6466a80ceae69a22e0ac7b4f309`, verified after harness write) |
| G15 | P1 | 1e23 → `"9.9999999999999991611392e+22"` vs JS `"1e+23"` | reproduced pre-fix | **Fixed** (Lane A: unified shortest-digits + ECMA notation `num_to_string`; also fixed `<1e21` integer-valued floats printing exact binary expansion) |
| G16 | P1 | step 1.5 → `["1".."5"]` vs JS `["{1..5}"]` | reproduced pre-fix | **Fixed** (Lane A). Expert text wrong on G16d: `maxLength: 0` errors in JS (`Math.min`, not falsy→10000) — followed the reference, not the prescription |
| G17 | P1 | wrapper parity (options coercion) | accepted on inspection | **Fixed** (Lane B: `napi/index.js` + `opts_arg`). Expert prescription corrected: reference boolean options are strict `=== true` except `keepEscaping` (truthy) — followed the reference |
| G18 | P1 | bench flaws (fixed-3.0 divisor, warmup-order, no cold case) | reproduced pre-fix (old harness inflated numbers) | **Fixed** (Lane D: same-expression gate/timing, batched clock every 128 ops, actual-elapsed denominator, alternating JS/RS order, cold/uncached compile with 20,000 distinct ranges, `jsMin`/`rsMin`/`jsP50`/`rsP50` recorded) |
| G19 | P1 | wire overflow / no `catch_unwind` | accepted on inspection | **Fixed** (Lanes A+C core, B napi: `guard()` + `catch_unwind`; deliberate-panic test verified JS Error, process stays alive) |
| G20 | P2 | no CI / ESM / portable test | accepted on inspection | **Fixed** (Lane D: `.github/workflows/tests.yml` 7-triple matrix — renamed from `ci.yml` at rebase to avoid a case-collision with the user's `CI.yml` build+publish pipeline; `napi/index.mjs` ESM verified `['a','b']`, portable `npm test` skips cleanly without a reference, hard-fails on explicit-but-missing `BRACES_REF`) |
| G21 | P2 | doc hygiene (stale numbers, wrong claims) | accepted on inspection | **Fixed** (README/BENCH/DIVERGENCES/FINDINGS/TIMELINE/conformance-report corrected; see Docs below) |
| G22 | P0 | **found by coordinator during verification, not by the expert** — Lane B's `opts_arg` rewrite introduced a ~3 µs / ~6× penalty for passing `{}` (16 option fields read unconditionally, ~40+ N-API calls) | micro-bench: `{}` 258,206/s vs `undefined` 1,519,987/s on the merged build; lane-A build only 1.55× | **Fixed** — (1) wrapper `nopts()` short-circuits empty plain objects to `undefined` (all 7 call sites); (2) Rust `opts_arg` present-keys iteration restored (`get_property_names`, read only present keys); (3) boolean readers use raw `napi_get_value_bool` for already-boolean values. Default expand 0.94× (stale build) → **1.63×** final; merged now matches lane A (242k vs 246k/s micro). Raw `binding.js` direct callers still pay the cost (internal only, documented in `lib.rs` comment) |

No gap was dismissed as a nitpick: every G1–G21 was either
reproduced, reproduced by a lane, or accepted on inspection and fixed.

## Extra fixes found by the lanes

- **Zero-padding** (`compile('{000..299}')` dropped padding; JS keeps
  it): found by Lane D, fixed by Lane A — root cause `has_padding`
  required a further digit after the leading-zero run. 11 padded cases
  now match.
- **G11/G12 residual docs**, **D1–D6** wrapper corners (padded-range +
  non-string transform → `String(val)` padded vs JS padStart TypeError;
  `capture:1` corner; `parse().input` absent by design; lone-surrogate
  input → U+FFFD; AST surrogate round-trip U+FFFD) — all documented in
  DIVERGENCES.md §8.
- Rust warnings 5+2 → **0**.

## Verification — final build (all green)

Build: portable release, no `RUSTFLAGS`, `CARGO_TARGET_DIR=/home/muse/.target/braces-rs-merged`,
`.node` rebuilt from `.so` (820,952 bytes, 2026-11-30 03:32:53 AEDT),
Node v20.19.4, rustc 1.98.1, box `src-repo-verify`.

| Gate | Result |
|------|--------|
| Rust core `cargo test --release -p braces-core` | **41 passed, 0 failed** (9 lib + 1 conformance + 7 CVE + 17 lane_a_gaps + 7 multigroup) |
| N-API lib `cargo test --release -p braces-napi --lib` | **5 passed, 0 failed** |
| Conformance `tools/check-conformance.js` | **1981 pass / 27 artifact / 0 real-fail / 2008 total** |
| Multigroup `napi/test-multigroup.js` | **88 assertions, 17 patterns** |
| CVE `napi/test-cve-2026-93687.js` | **62 assertions** |
| Artifacts `napi/test-corpus-artifacts.js` | **71 assertions, 27 cases** |
| Adversarial `napi/test-adversarial.js` | **126 assertions, 111 cases, dual-mode**; **100 assertions, 98 cases, standalone** |
| Silence gate `tools/check-silence.sh` | **OK** |
| CVE @ 1 MB stack (`ulimit -s 1024`) | **OK (62 assertions)** |
| Deep chain @ 512 KB stack (`ulimit -s 512`, parse/expand/compile/stringify of `'{'×4999+'a'+'}'×4999`) | **OK** |
| ESM smoke `import('./napi/index.mjs')` | **`['a','b']`** |
| Warnings | **0** |

P0 probe re-run on the merged build: G1, G2, G3, G4, G7, G8, G15, G16,
zero-padding, G5 all match the JS reference. Residuals: G11 text-root,
G12 AST round-trip, G6 2^53 (see table).

### Benchmarks — final clean run (run D, 2026-11-30)

`bench/bench.js` on the box, portable build, 5 reps × 3 s, median.
`bench/results.json` md5 `fb87e6466a80ceae69a22e0ac7b4f309`
(Node v20.19.4, rustc 1.98.1, `rustflags: ''`, `machine: linux/x64`).
Load context: box shared with kernel lanes T754/T755 during the run;
per-rep spread recorded (`jsMin`/`rsMin`) — e.g. small-list rs
616k–996k across reps.

**19 of 19 patterns win.** Range 1.08×–4.14×.

| pattern | js ops/s | rs ops/s | speedup |
|---------|---------:|---------:|--------:|
| literal | 534,431 | 1,494,482 | 2.80x |
| small list | 240,220 | 995,588 | 4.14x |
| padded range | 41,818 | 69,475 | 1.66x |
| stepped range | 208,727 | 388,026 | 1.86x |
| alpha range | 249,918 | 406,901 | 1.63x |
| nested | 133,961 | 215,092 | 1.61x |
| big range | 10,807 | 14,316 | 1.32x |
| multi-group | 2,674 | 5,196 | 1.94x |
| non-flat multi-group | 30,998 | 69,087 | 2.23x |
| expand nodupes | 152,730 | 206,059 | 1.35x |
| compile padded | 311,379 | 627,715 | 2.02x |
| compile stepped | 539,798 | 962,677 | 1.78x |
| compile flat | 770,173 | 831,008 | 1.08x |
| compile nested | 570,695 | 642,905 | 1.13x |
| compile nested deep | 423,525 | 537,465 | 1.27x |
| default compile | 672,264 | 789,304 | 1.17x |
| default expand | 153,424 | 249,690 | 1.63x |
| expandMany batch-100 | 791 | 1,572 | 1.99x |
| compile cold (uncached) | 109,925 | 303,712 | 2.76x |

Honest caveat: `compile flat` at 1.08× is within noise of parity
(0.74× / 1.07× / 1.08× across the three clean runs of the new
harness) and loses on every build measured including the pre-review
one — a pre-existing FFI floor on a sub-microsecond pattern, not a
regression. It is reported as a thin win, not hidden.

### Stale-build incident (caught before it shipped)

The first "full battery" and bench runs B/C ran on a **stale `.node`**:
the present-keys `opts_arg` rewrite failed to compile (`JsString`
not imported in `crates/braces-napi/src/lib.rs`), the napi CLI's
error trace was mistaken for its known EPERM copyfile failure, and
the manual `cp` copied the old `.so`. Caught when `cargo test -p
braces-napi --lib` failed with E0425. Fixed with the one-line import,
rebuilt with `cargo build` exit code verified (rc=0, fresh `.so`
820,952 bytes), and **run D + the final battery above were re-run on
the true final build**. Lesson recorded: never infer a build from
the CLI trace — check `cargo`'s exit code and the `.so` mtime/size.

## Docs updated

- README.md — perf table rewritten from run D (19 rows, thin-win
  caveat); adversarial counts 126/100; usage examples fixed; UTF-16
  claim qualified; Correctness section (multigroup 88, CVE 62,
  adversarial 126/100); Security section (iterative walkers, 512 KB).
- BENCH.md — run-D header/method/results, portable build, load
  context, compile-flat caveat, multi-group 1.94×.
- DIVERGENCES.md — §2 fixed (transform 2 args, 3 string tags map,
  padded-range + non-string transform, strict booleans except
  `keepEscaping`, `capture:1` corner); §7 CVE updated; new §8
  residual divergences.
- FINDINGS.md — `wrap` line (compile forces `wrap:false` after user
  options); dollar-brace item (`expand('${1..3}')` literal vs
  `compile` regex).
- TIMELINE.md — commits after `3ad3709` are agent-authored.
- tools/conformance-report.md — corpus md5 corrected to
  `6d919913411124382069bb6bb4005eb5`; result 1981/27/0.
- PUBLISH.md + napi/README.md + napi/package.json — packaging facts,
  neutral description, `engines >= 18`, `types: index.d.ts`,
  `exports` map.
- New: `.github/workflows/tests.yml`, `napi/index.d.ts`,
  `napi/index.d.mts`, `napi/index.mjs`, `napi/test-adversarial.js`,
  `napi/test-types.ts` (dev-only, not in `package.json` files),
  `crates/braces-core/tests/lane_a_gaps.rs` (17 tests).
- Deleted: `bench/micro2.js` (called nonexistent `mkstrings`).
- `serde`/`serde_json` removed from both `Cargo.toml`s (and
  `Cargo.lock`).

## Commits

- Fix commit: `9585852` (rebased onto `9d82d5c`; pre-rebase hash
  `52db97037c4f58b3cdc1f3589bb434f1f94bf7b0`) — `fix: expert-review gaps G1-G22 — crashes, CVE stack safety, wrapper parity, bench, packaging`
- This report: added in the `docs: expert review report 2026-11-30`
  commit (the commit that adds this file)
- Pushed fast-forward to `origin/master`; remote head == local head
  verified; tree clean. No force-push.

## Remaining items needing the user's decision

1. **npm publish** — the mechanism is now wired, not missing: the
   user's Oct-21 `.github/workflows/CI.yml` publishes on `v*` tags
   (`npm publish --access public --provenance`, `NODE_AUTH_TOKEN`
   from the `NPM_TOKEN` repo secret). Still needed from the user:
   confirm the `NPM_TOKEN` secret exists and tag a release (`v*`).
   Never attempted by the agent. (Only `linux-x64-gnu` prebuild
   exists locally — other platforms build in CI.)
2. **2026-10-20 history question — ANSWERED by the rebase**: the
   Oct-21 line (`3ad3709` merge-base) shows the rewrite WAS the
   user's own work — he re-committed the Oct-20 agent work under his
   name plus CI/publish, head `9d82d5c`. No longer open.
3. **Residual divergences** (documented, no action unless the user
   wants them closed): G6 2^53 safety behaviour; lone-surrogate
   input/AST round-trip (needs `&[u16]` core entrypoints); G11
   text-root `[]` vs TypeError; `parse().input` absent by design;
   D1/D2 option-coercion corners.
4. **Compile flat 1.08×** — thin win within noise of parity; closing
   it further would need FFI-floor work with no clear payoff.
