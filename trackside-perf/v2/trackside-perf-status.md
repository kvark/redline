# trackside perf status (v2 round)
- 08:06 PST: resumed after Overseer hold on #59. Earlier data: /tmp/tsperf/FINDINGS.md, results*.txt.
- Overseer's own numbers (/workspace/rl59/review/perf.txt, default mode wall-clock) put pre->main at ~+6.6% cpu_mean and pre->PR ~+7.8%; PR vs main ~+1%. My -1.8% vs main was noise-level. The pre->main gap (~7%) is real.

## perf record by thread (cpu-clock 499 Hz, 40 sim-s, --frame-dt 0.1, 401 frames; ff6486d vs #59 484df7e), files /tmp/tsperf/pc-*.txt
samples (1 sample = 2 ms): total / main thread / one llvmpipe worker (x7)
- pre run1: 70.7k / 17.7k / ~6.6k ; run2: 69.9k / 17.6k / ~6.5k
- PR  run1: 76.8k / 18.7k / ~7.2k ; run2: 75.1k / 18.0k / ~7.1k
=> PR is +7.4..8.6% total samples. ~85% of the extra is in the 7 llvmpipe worker threads (rasteriser + JIT fragment shading: fill), ~15% in the main thread (vertex shading / draw submission / sim). Shader frames are JIT with no symbols.
## A/B matrix, process CPU seconds (--frame-dt 0.1, 700 frames, interleaved, load 2-5). Files results7.txt (3 rounds), results8.txt (running)
results7 (3 rounds mean): ff6486d 250.1 | #59 (484df7e) 270.1 (+8.0%) | #59 with stand+canyon geometry moved 100 km away (submitted, clipped, never shaded) 257.7 (+3.0%) | #59 without stand+canyon 259.8 (+3.9%)
=> submitting the geometry (vertices, 14 draws, both passes' vertex stage) costs ~0 (far ~= absent). The ~10-12 s (4.2-4.6%) is the on-screen FILL of stand+canyon.
Shadow pass: REDLINE_NO_SHADOWS=1: ff6486d 207.5, #59 221.5. Shadows are ~17-18% of ALL CPU in both. Gap without shadows +6.7% vs +8.0% with => ~30% of the gap (6 s of 20 s) is the shadow pass (walls rasterised into the 512 map + shadow lookups), ~70% main pass.
results8 round 1 (partial): ff6486d 252 | bec0728 271 | cc51624 273 (so #57 speed FX ~0) | PR minus stand/canyon 257 | minus stand/canyon/barriers/boards 252 | minus whole trackside 252.
=> everything outside the trackside kit is neutral; barriers+boards ~ +1.5-2%, stand+canyon fill ~ +4-5%.

- 09:20 results8 final (3 rounds, CPU s): ff6486d 255.3 | bec0728 269.8 | cc51624 273.6 (+7.2%) | minus stand+canyon 260.5 | minus +barriers+boards 255.8 | minus whole trackside 254.4. => stand+canyon fill ~13 s (5.0%), barriers+boards ~4.7 s (1.8%), #57 ~1.4%, rest ~0.
- PR comment with attribution posted (issuecomment-7706906399). Now testing draw order (trackside before terrain, RL_FIRST) for early-z.
- 09:35 draw order test (RL_FIRST, trackside before terrain, exp binary): base 278.9 vs first 275.0 CPU s (-1.4%, rounds -1/-5/-5 s), trace identical. Implemented for real in work branch (commit locally): scenery before terrain + PAINTS order (big occluders first), crowd torso+shoulders+pale head over dark/mauve coats, back-wall/tier end caps restored at stand ends, rear faces restored for canyon/mesa/back wall, new --camera az,alt,dist,height flag. Benchmarking v3 vs main/pre (results10.txt).
- 09:50 results10 (4 rounds, load rising, noisy): pre 282.1 | cc51624 301.3 | v3 (reorder + new crowd) 303.5. Reordering draw order showed no gain (RL_FIRST -1.4% was within noise) -> reverted reorder, kept crowd/end caps/--camera as v4.
