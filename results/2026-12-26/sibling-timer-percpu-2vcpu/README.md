# Two-vCPU sibling timer counters during peer pause

This current-build run used QEMU 11.1.4 and Linux 6.18.68-1-lts with two
clones, each configured with two guest vCPUs. For each of three trials, the
probe paused A while B ran, then paused B while A ran. The sibling was sampled
over an approximately 1.2-second interval.

| Paused clone | Running sibling | Timerfd expiration delta | Aggregate `LOC` delta | CPU 0 / CPU 1 `LOC` deltas |
| --- | --- | ---: | ---: | --- |
| A | B | 120–121 | 261–274 | 13–16 / 250–258 |
| B | A | 121 | 261–276 | 250–264 / 9–12 |

All six trials passed. The target clone stayed QMP-paused, its sibling stayed
QMP-running and answered `PONG`, and each sibling's timerfd and guest-visible
local-timer counters advanced. Per-CPU values sum to the aggregate `LOC`
delta. The concentration on one CPU differs between A and B in this sample;
the counters alone do not explain guest scheduling or prove specific APIC
delivery timing. They also cannot show pending interrupts in the clone while
it is paused.

Raw output: [`result.json`](result.json). Reproduce on a host with working
QEMU/KVM and enough memory headroom:

```sh
cargo run -- probe \
  --vcpus 2 \
  --skip-guest-oom \
  --sibling-timer-isolation \
  --divergence-percent 0 \
  --out /path/to/new-output
```
