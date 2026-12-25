# Complete eight-clone KSM divergence point at 100%

All six paired runs completed at 100% requested test-region divergence with
eight clones. Arm order alternated across three control-first and three
KSM-first pairs. Host KSM started at `run=0` and was restored to `run=0` after
the run. The saved `sweep.json` reports status `complete`.

The control-minus-KSM baseline-to-clone cgroup `anon` growth difference had a
median of 23,552,000 B (range 6,950,912–36,212,736 B). The corresponding
`memory.current` difference median was 21,221,376 B. Clone RAM-mapping PSS
reduction had a median of 8,162.5 KiB. Positive values indicate a larger
measured charge/PSS in the control arm for those reported metrics; cgroup
accounting does not capture every host allocation and this one-host synthetic
measurement is not a whole-host savings estimate.

See the [six-point consolidated analysis](../eight-clone-cgroup-divergence-6x6/README.md)
for all divergence levels and the earlier incomplete attempt's diagnostic
record in [`the 50/100 retry`](../eight-clone-cgroup-divergence-50-100-6x6/README.md).
