# FINDINGS — braces-rs box bench (BENCH lane), 2026-11-30

- Lane: BENCH (box `gsai`, clone `/mnt/sdc3/muse/braces-rs`, HEAD `ff0884f`)
- Run: fallback bench 10:36:14–10:46:48 AEDT 2026-11-30, `node bench/bench.js
  /mnt/sdb1/braces-rs/micromatch-braces /mnt/sdc3/muse/braces-rs/napi`, exit 0
- Equivalence gate: 19/19 ok — outputs byte-identical before timing
- Methodology: shipped harness only (warmup 5000, 5 reps x 3000 ms, batch 128,
  coldN 20000), NO RUSTFLAGS, NO `-C target-cpu=native`
- Toolchain: Node v20.19.4, rustc 1.98.1 (48a229cea 2026-09-01),
  `rustflags: ""`, machine linux/x64, Intel i7-7700 @ 3.60GHz (8 CPUs)
- **OVERALL VERDICT: PASS — 19/19 patterns > 1.0x (median), range 1.14x–3.90x.**
  Caveat (read first): this was a FALLBACK run under heavy load, NOT a quiet
  run — see "Quiet window" below. Absolute ops/s are depressed 6–60% vs run D.
  The gate passes, but these numbers are noisy; a quiet-window re-bench is
  recommended before publishing them.

## 1. Binary verification (step 1 — PASS, no rebuild)

- `.verify-ready` present, touched 08:43 AEDT 30 Nov (VERIFY lane)
- `.node`: `napi/braces-rs.linux-x64-gnu.node`, 820,952 bytes, mtime 08:41 AEDT
- md5 `40c6ad52c240c42f2767a0e3ea19eb76` — matches the expected fingerprint
  exactly, re-checked before the bench (driver pre-bench state) and after it.
  No rebuild was done.
- `bench/results.json` (run D) md5 before bench: `fb87e6466a80ceae69a22e0ac7b4f309`;
  backed up to `/mnt/sdc3/muse/braces-bench/results-runD.json` (same md5).
- New `bench/results.json` md5: `5ea1dfb6cd21040e253ec262b3296eb0`.

## 2. Quiet window (step 2 — NEVER QUIET in the 2 h window)

Criteria: 1-min loadavg < 2.0 AND no run_kernel/QEMU AND no single process
above ~50% CPU. 14 checks total (2 coordinator pre-checks + 12 driver checks,
10 min apart, 08:44–10:36 AEDT). **0/14 quiet.** Full log:
`/mnt/sdc3/muse/braces-bench/quiet-window.log`.

- 08:44:35 load 3.23/3.29/2.74, qemu=0, max 78.2% input-remapper-control
  (transient, 0:00 TIME) — NOT quiet (load, maxcpu)
- 08:45:01 load 2.64/3.15/2.71, qemu=0, max 52.6% pro_node_box.py (quill) —
  NOT quiet (load, maxcpu)
- #1 08:46:11 load 3.06/3.14/2.73, qemu=0, max 336% kevin tsx node —
  NOT quiet (load, maxcpu)
- #2 08:56:11 load 11.37/10.68/6.96, qemu=0, max 485% Vistiq blender —
  NOT quiet
- #3 09:06:12 load 4.67/9.12/8.46, qemu=0, max 482% Vistiq pytest —
  NOT quiet
- #4 09:16:12 load 17.60/13.62/11.06, qemu=1, max 405% Vistiq blender —
  NOT quiet
- #5 09:26:12 load 12.33/13.50/12.52, qemu=1, max 349% recompute_600_bf16.py
  (neural Lane C) — NOT quiet
- #6 09:36:13 load 15.29/14.30/13.09, qemu=0, max 373% recompute_600_bf16.py —
  NOT quiet
- #7 09:46:13 load 9.69/12.48/13.13, qemu=1, max 360% recompute_600_bf16.py —
  NOT quiet
- #8 09:56:13 load 23.40/19.33/15.39, qemu=3, max 368% recompute_600_bf16.py —
  NOT quiet
- #9 10:06:13 load 19.41/20.67/17.98, qemu=4, max 335% recompute_600_bf16.py —
  NOT quiet
- #10 10:16:13 load 16.46/17.02/17.40, qemu=1, max 497% Vistiq blender —
  NOT quiet
- #11 10:26:13 load 11.39/12.07/14.84, qemu=1, max 322% recompute_600_bf16.py —
  NOT quiet
- #12 10:36:14 load 16.85/14.00/14.22, qemu=1, max 370% Vistiq `vistiq loop` —
  NOT quiet

Quietest observed: check #1, load 3.06 / max 336% at 08:46:11 — still not
quiet (load > 2.0 and a 336% hog). The box never quieted: neural Lane C
recompute (337–373% for hours), Vistiq blender/pytest/loop (322–497%),
kernel `run_kernel` T767 (97.8%, from 09:51), and the Kevin tsx node kept
load at 3–23 all window. Per the brief, the bench ran ONCE at window end
(10:36:14) as a FALLBACK run — this is not claimed as a quiet run.

Pre-bench state 10:36:14: load 16.85/14.00/14.22. Top processes: Vistiq
`vistiq loop` 369%, neural recompute_600_bf16.py 337% (63% MEM),
kernel `run_kernel` T767 97.8%, xkeysnail 50.0% (transient, 0:00 TIME).
Bench-end load 14.95/19.06/17.06.

## 3. Results — new run vs run D (median ops/s, 5 reps x 3 s)

Run D baseline: 2026-11-30, portable build, md5
`fb87e6466a80ceae69a22e0ac7b4f309`, 19/19 win, 1.08x–4.14x.

| pattern | new js | new rs | new speedup | new jsMin | new rsMin | run-D speedup | delta | verdict |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| literal (no braces) | 288346 | 903124 | 3.13x | 285254 | 900895 | 2.80x | +0.33 | WIN |
| small list | 136644 | 532467 | 3.90x | 131460 | 515547 | 4.14x | -0.24 | WIN |
| padded range | 22844 | 40005 | 1.75x | 20363 | 33211 | 1.66x | +0.09 | WIN |
| stepped range | 210965 | 300388 | 1.42x | 202030 | 260919 | 1.86x | -0.44 | WIN |
| alpha range | 189839 | 349341 | 1.84x | 184227 | 306892 | 1.63x | +0.21 | WIN |
| nested | 103993 | 169735 | 1.63x | 96635 | 159701 | 1.61x | +0.02 | WIN |
| big range | 8067 | 11426 | 1.42x | 7422 | 10681 | 1.32x | +0.10 | WIN |
| multi-group | 1988 | 3803 | 1.91x | 1716 | 3689 | 1.94x | -0.03 | WIN |
| non-flat multi-group | 17009 | 35205 | 2.07x | 14989 | 32582 | 2.23x | -0.16 | WIN |
| expand nodupes | 68673 | 160460 | 2.34x | 65596 | 133077 | 1.35x | +0.99 | WIN |
| compile padded | 253186 | 455279 | 1.80x | 240548 | 437866 | 2.02x | -0.22 | WIN |
| compile stepped | 233080 | 440450 | 1.89x | 227791 | 390882 | 1.78x | +0.11 | WIN |
| compile flat | 309867 | 354700 | 1.14x | 275128 | 285607 | 1.08x | +0.06 | THIN |
| compile nested | 254884 | 307847 | 1.21x | 236574 | 277796 | 1.13x | +0.08 | WIN |
| compile nested deep | 170462 | 222948 | 1.31x | 150434 | 162831 | 1.27x | +0.04 | WIN |
| default compile | 335206 | 383635 | 1.14x | 249545 | 326108 | 1.17x | -0.03 | THIN |
| default expand | 125731 | 187637 | 1.49x | 122662 | 172533 | 1.63x | -0.14 | WIN |
| expandMany batch-100 | 678 | 1481 | 2.19x | 621 | 1221 | 1.99x | +0.20 | WIN |
| compile cold (uncached) | 65643 | 203782 | 3.10x | 54622 | 164828 | 2.76x | +0.34 | WIN |

Verdict key: WIN = median speedup >= 1.20x; THIN = 1.0x–1.20x median win
(no pattern fell in the 1.0x–1.05x band); FAIL = <= 1.0x (none).
Count: 17 WIN, 2 THIN, 0 FAIL. No confirmation run was needed (no pattern
<= 1.0x) and no expert consultation was made.

## 4. Honest read — what the deltas do and do not mean

- Load hit both sides: every absolute ops/s number is DOWN vs run D
  (js -1% to -60%, rs -6% to -59%). The compile family fell most
  (~50–60%: compile flat js 770k->310k, rs 831k->355k), as expected —
  sub-microsecond patterns are the most scheduling-jitter sensitive.
- `expand nodupes` +0.99 (1.35x -> 2.34x) is a LOAD ARTIFACT, not a real
  improvement: JS collapsed 55% (152,730 -> 68,673) while RS fell only 22%
  (206,059 -> 160,460). Under contention V8 suffers more than the native
  call. Do not cite 2.34x as the build getting faster.
- `stepped range` -0.44 (1.86x -> 1.42x) is the mirror image: RS fell 23%
  while JS was flat (+1%). Same load noise, opposite direction.
- Thin patterns: `compile flat` 1.14x (was 1.08x) and `default compile`
  1.14x (was 1.17x). Their per-rep ranges OVERLAP under load: worst-rep RS
  vs median JS is 0.92x (compile flat, rsMin 285,607 vs js 309,867) and
  0.97x (default compile, rsMin 326,108 vs js 335,206); `compile nested
  deep` is 0.96x on the same measure. Min-vs-min still wins (compile flat
  1.04x, default compile 1.31x, nested deep 1.08x), and the medians clear
  the gate — but under load these three are within noise of parity on
  their worst reps. Run D had the same shape for compile flat (rsMin only
  just above jsMin) and compile nested (run-D min-vs-min 1.00x).
- The speedups mostly HELD despite the load (11 of 19 within +/-0.25x of
  run D, 5 up, 3 down by more than 0.25x). That is a gate re-confirmation,
  not clean publication numbers.

## 5. Gate (step 4)

- Gate: EVERY pattern > 1.0x vs JS (median). Result: 19/19 PASS.
- No pattern <= 1.0x, so no confirmation run and no expert ask were
  triggered. No perf fix was implemented in this lane (none needed).
- `.bench-ready` touched 2026-11-30 ~10:52 AEDT (all patterns > 1.0x).

## 6. Recommendation to the coordinator

Accept the gate PASS on this binary (the superiority claim re-confirms
under adverse load), but do NOT publish this run's table as the clean
numbers: re-bench in a genuinely quiet window when the box frees up
(neural Lane C recompute + Vistiq + kernel lanes were the blockers), and
use that run for README/BENCH.md. If a quiet window never comes, this
fallback run stands as the honest record — with its load context attached,
never quoted without it.

## 7. Artifacts

- Findings (this file): `/mnt/sdc3/muse/braces-rs/FINDINGS-BOX-BENCH.md`
- New results: `/mnt/sdc3/muse/braces-rs/bench/results.json`
  (md5 `5ea1dfb6cd21040e253ec262b3296eb0`)
- Run-D backup: `/mnt/sdc3/muse/braces-bench/results-runD.json`
  (md5 `fb87e6466a80ceae69a22e0ac7b4f309`)
- Quiet-window log + driver: `/mnt/sdc3/muse/braces-bench/quiet-window.log`,
  `/mnt/sdc3/muse/braces-bench/driver.sh`
- Markers: `/mnt/sdc3/muse/braces-rs/.verify-ready` (08:43),
  `/mnt/sdc3/muse/braces-rs/.bench-ready` (touched this run)
