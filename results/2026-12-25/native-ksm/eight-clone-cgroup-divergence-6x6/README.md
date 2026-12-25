# Eight-clone KSM cgroup divergence sweep (partial)

The sweep began with host KSM disabled and ended with it disabled; restoration
was verified. Six pairs completed at each of 0%, 5%, 10%, and 25% divergence,
with three control-first and three KSM-first pairs per point. Every recorded
cgroup OOM counter was zero, and all saved checksums verify.

The 50% point failed in its first control-first pair during the KSM arm with
DenseVM exit code 1. The previous runner version did not preserve its terminal
transcript or the already completed control-arm result, so the failure reason
cannot be recovered from these artifacts. The sweep stopped there; 100% was
not run. KSM was restored to its initial value after the failed arm. The
repeat harness now saves streamed logs and completed arm JSON on failure for
the retry.

## Completed points

The cgroup `anon` values below are the paired control-minus-KSM difference in
growth from the conventional-baseline snapshot to the clone snapshot. Positive
values mean the control cgroup's anonymous-memory charge grew more. The
`memory.current` difference is reported too; file-cache differences were
small around the median but varied across trials.

| Requested divergence | Pairs | Median `anon` difference | Range | Median `memory.current` difference | Median RAM-mapping PSS reduction |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0% | 6 | +28,510,208 B | +18,178,048 to +55,771,136 B | +25,853,952 B | 8,206 KiB |
| 5% | 6 | +35,248,128 B | +17,420,288 to +40,329,216 B | +38,574,080 B | 8,546.5 KiB |
| 10% | 6 | +29,677,568 B | +19,021,824 to +37,543,936 B | +27,983,872 B | 7,956 KiB |
| 25% | 6 | +30,623,744 B | +17,649,664 to +42,319,872 B | +28,739,584 B | 8,234 KiB |

The four completed points show positive cgroup `anon` differences, but no
monotonic relationship with requested divergence. The sample does not yet
cover 50% or 100%, uses one host and synthetic workload, and does not include
all possible host/KVM allocations. Treat these as scoped measurements, not a
general density guarantee. [`divergence.svg`](divergence.svg) plots both the
observed cgroup `anon` difference and RAM-mapping PSS difference; `divergence.csv`
contains the plotted values. The failed and unrun points remain visibly marked.

## Resume the missing points

After inspecting the failure, run the missing points in a new output directory
so the completed evidence above remains immutable:

```sh
experiments/cgroup/run-ksm-divergence-sweep.sh \
  --out results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-50-100-6x6 \
  --percentages 50,100 \
  --runs-per-point 6 --count 8 --sudo-ksm --alternate-order
```

The retry's `trial-01/runner.log` will retain the probe's failure diagnostics
if the 50% KSM arm fails again. Its point summaries can be compared with the
completed 0–25% samples above.
