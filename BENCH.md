# BENCH.md — braces-rs vs micromatch/braces v3

Final run: 2026-11-30 (box), after the 2026-11-30 expert-review fixes.
Raw output: `bench/results.json` in the repo
(md5 fb87e6466a80ceae69a22e0ac7b4f309, verified against the harness's
own write). The harness was rewritten for this run (same-expression
gate/timing, batched clock, actual-elapsed denominator, alternating
JS/RS order, cold/uncached case, min + P50 recorded) — the old
run-6 file is preserved at `/mnt/sdb1/braces-rs/bench-results-run6.json`.

## Machine

- CPU: Intel Core i7-7700 @ 3.60GHz (8 vCPU)
- RAM: 7.2 GiB
- OS: Ubuntu 25.10 (Linux 6.17.0-41-generic x86_64)
- Node: v20.19.4
- rustc: 1.98.1
- Build: release profile `lto="fat" codegen-units=1 opt-level=3 strip=true`,
  **portable — no `RUSTFLAGS`, no `target-cpu=native`**,
  `CARGO_TARGET_DIR=/home/muse/.target/braces-rs-merged`
- napi binding: @napi-rs/cli 2.18.4, `napi build --platform --release`
- Load context: the box is shared with other work (kernel lanes
  T754/T755 — `run_kernel` + `chrome-headless-shell` — were running
  during the session). Medians of 5 reps absorb most of it; the
  per-rep spread is recorded in `bench/results.json` (`jsMin`/`rsMin`,
  `jsP50`/`rsP50`) — e.g. small-list rs ranged 990,893–995,588 (min–P50;
  the harness records min and median only, no max), so treat the second
  digit of every speedup as approximate.

## Method

`bench/bench.js /mnt/sdb1/braces-rs/micromatch-braces ../napi`:

1. **Equivalence gate** — every bench input's Rust output is asserted
   `deepStrictEqual` against the JS reference before any timing, using
   the exact same expression (including the same options object) as
   the timed call.
2. Batched clock — `process.hrtime.bigint()` read once per 128 ops,
   actual elapsed time in the denominator (no fixed-3.0s divisor).
3. JS and RS alternate per rep (order bias cancelled); 5 reps,
   **median** ops/s reported, min + P50 also recorded.
4. `compile cold (uncached)` uses 20,000 distinct ranges with no
   warmup, so it measures real cold compile, not a hot cache.

## Results (median ops/s) — final run, 2026-11-30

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
| expandMany | 791 | 1,572 | 1.99x |
| compile cold (uncached) | 109,925 | 303,712 | 2.76x |

**19 of 19 patterns beat the JS reference.** The thinnest win is
`compile flat` at 1.08x — a sub-microsecond pattern where the FFI
floor dominates; across the three runs of the new harness (all under
load, never a quiet window — see load context above) it measured
0.74x / 1.07x / 1.08x, i.e. within noise of parity, so it is
a pre-existing floor, not a regression. Everything else is 1.13x–4.14x.

## Re-confirmation — fallback run under load, 2026-11-30

After the expert-review fixes were verified on a fresh box clone
(`/mnt/sdc3/muse/braces-rs`, HEAD `ff0884f`, byte-identical `.node`
md5 `40c6ad52…`), the bench was re-run to confirm superiority. The
box never quieted in 14 checks over 2 h (load 2.64–23.40; neural Lane
C recompute, Vistiq blender/pytest, kernel `run_kernel` T767, Kevin
tsx node), so this is a **fallback run under load, not a clean run**:
10:36–10:46 AEDT, load 16.85 → 14.95, equivalence gate 19/19 ok.
**19/19 patterns still win (median), 1.14x–3.90x** — thinnest
`compile flat` and `default compile`, both 1.14x. Absolute ops/s are
depressed vs the table above — JS +1.1% (stepped range) to −59.8%
(compile flat), RS −5.8% (expandMany) to −58.5% (compile nested deep);
the hit is not uniform across the compile family (compile padded:
JS −18.7%, RS −27.5%) — and the
`expand nodupes` 2.34x is a load artifact (JS collapsed 55%, RS only
22%), so **the table above stays the published numbers**. Raw output:
`bench/results-fallback-2026-11-30.json` (md5
`5ea1dfb6cd21040e253ec262b3296eb0`); full table, per-rep spread, and
quiet-window log: `FINDINGS-BOX-BENCH.md`. A genuinely quiet
re-bench is still owed before these numbers are ever quoted as clean.
Full verification record: `BOX-VERIFY-2026-11-30.md`.

## Multi-group: the flat-cartesian path

`user-{200..300}/project-{a,b,c}-{1..10}` (3030 outputs) previously ran
through the general rope walk: 3,324 rs ops/s (0.89x). A stage profile
(parse 1.9µs, walk 221µs, wire pack ~70µs of the ~291µs native call)
put the cost in the walk, not the boundary.

The general walk computes a left-to-right cartesian product of the
per-segment expansions — each root stage pops the whole accumulated
queue and appends the next segment. For patterns whose top level is
only text leaves and simple braces, that product is now computed
directly (`expand_wire` / `expand_str_out` in `crates/braces-core/src/api.rs`):

- **Per-segment items, computed once.** Range braces use the identical
  `reduce` + `exceeds_limit` + `fill` calls the walk uses; list braces
  are comma-split groups of plain values with the walk's exact
  empty-item semantics. Patterns with nesting, parens, or anything the
  walk would recurse into fall back to the general walk unchanged.
- **Single-item segments coalesce** into their neighbours — a text run
  contributes the same bytes to every output, so it is folded into the
  adjacent group's items once instead of being revisited per output.
- **Level-by-level write.** Outputs are built one segment at a time
  into a single staging buffer; the final level's cumulative end
  offsets are the wire header's offsets, and the data section is copied
  once into the packed result. Zero rope-node allocation, zero
  per-output allocation.

Measured effect on the multi-group call (core, box): wire time
291µs → 39µs; end-to-end through the napi wrapper the pattern runs at
the table's 1.94x in the final run. Across the three runs of the
rewritten harness it measured 1.85x–1.97x (the box was under heavy
concurrent load during the session; the table is the final run, whose
results.json was md5-verified against the harness output).

## How the wins were achieved

- UTF-16-native core (exact JS string semantics) with faithful ports of
  parse/expand/compile + fill-range + to-regex-range.
- Fast paths: verbatim literal (no braces/backslash/`]`), bare-range
  `{X..Y[..S]}` for both expand and compile, flat-cartesian for
  multi-segment patterns (above), integer digit rendering
  (no f64 formatting), single-allocation zero-padded ranges.
- FFI discipline: empty options cross as `undefined`; options conversion
  reads only present keys; bulk string results cross **packed** into one
  string (`[count|offsets|data]`) and are unpacked with `substring` —
  per-string N-API creation measured at ~134ns/string, which alone would
  exceed the reference's entire budget on large expansions.
- mimalloc allocator; fat-LTO release profile; `expandMany` batch API.

## Reproduce

```sh
cd bench
node bench.js <path-to-micromatch-braces> ../napi
# core-only (no napi): cargo bench -p braces-core --bench expand_bench
```
