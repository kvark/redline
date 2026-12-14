# trackside perf findings (written 01:59 PST)
Method: --script race --frame-dt 0.1 (deterministic 700 frames), process CPU time (user+sys incl children) + render_mean; runs interleaved, only when no other race running.
Backend on lavapipe: Rasterizer (forward pass + 512 directional shadow map), NOT ray tracing. All object geometry is drawn in both passes, no culling.
Round data: results.txt (noisy wall-clock, load 10+; discard), results2.txt (bec0728 A/B), results3.txt (cur=cc51624 vs v1), results5.txt (v2).
- pre ff6486d: cpu_total ~245-250s, render_mean ~92-95ms
- bec0728/cc51624: cpu_total ~267-270s (+7..9%), render +3.3%
- skip stand: ~-3%; skip canyon: ~-4%; skip both == pre (246-251s) although boards+barriers still add 18k verts => cost tracks covered pixels (fill) not vertex count.
- startup (31 frames) differs by <0.5s: not asset load.
- per-frame render ms vs frame: gap is spread over the lap (+3ms avg), no single hotspot visible with 2 runs.
- v1 (cull hidden faces, heads, darker rock): no change vs cur (vertex count 50.2k->47.6k)
- v2 (v1 + canyon rise*0.8, mesa 18x22 smaller): q1 258.8s vs pre 245.0 (+5.6%)
