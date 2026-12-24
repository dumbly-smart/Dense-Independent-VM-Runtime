# Native host KSM divergence sweep

Status: **complete**. Points: 0%, 5%, 10%, 25%, 50%, 100%. Pairs per point: 3. Clones: 2.

Host KSM started at `0` and ended at `0`; restoration verified: `True`.
Each point has three sequential paired runs on QEMU 11.1.4, Linux
6.18.68-1-lts, two 256 MiB synthetic-initramfs clones, and 4 KiB host pages.
The KSM-off control processes reported zero merged pages at every point; both
clone processes were mergeable in every KSM arm.

## Per-process and PSS measurements

Values are medians with the three-run range in parentheses. KSM page and KSM
KiB fields are sums across the two clone QEMU processes. The PSS reduction is
control summed clone PSS minus KSM-arm summed clone PSS after the probe; it is
descriptive and is not an estimate of net host memory saved by KSM.

| Requested divergence | Clone `ksm_merging_pages` | Clone RAM mapping KSM (KiB) | Process `ksm_process_profit` (bytes) | Clone process PSS reduction (KiB) | RAM mapping PSS reduction (KiB) |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0% | 783 (771–841) | 2,456 (2,348–2,692) | 3,118,016 (3,071,424–3,354,688) | 5,506 (5,426–5,934) | 1,311 (1,169–1,464) |
| 5% | 821 (747–836) | 2,600 (2,300–2,648) | 3,271,168 (2,973,440–3,323,072) | 5,467 (5,056–5,833) | 1,286 (986–1,327) |
| 10% | 814 (769–823) | 2,568 (2,396–2,572) | 3,243,520 (3,060,672–3,272,000) | 5,544 (5,363–5,710) | 1,062 (898–1,293) |
| 25% | 802 (695–814) | 2,524 (2,100–2,588) | 3,184,256 (2,752,448–3,238,848) | 5,560 (5,160–5,721) | 1,118 (946–1,257) |
| 50% | 746 (739–794) | 2,268 (2,236–2,488) | 2,945,984 (2,940,608–3,163,392) | 5,823 (5,372–5,890) | 1,266 (1,113–1,439) |
| 100% | 814 (786–884) | 2,580 (2,456–2,756) | 3,240,064 (3,128,704–3,495,616) | 5,448 (5,435–5,487) | 974 (968–1,005) |

The process-level counters confirm KSM merging in the clone processes across
all six divergence levels. They show no monotonic relationship between
requested divergence and merged pages, KSM KiB, process profit, or PSS
reduction in these three-run samples. Median clone `ksm_merging_pages` ranges
from 746 to 821, and RAM-mapping KSM ranges from 2,268 to 2,600 KiB. The
process-PSS reduction ranges from 5,448 to 5,823 KiB, while the RAM-mapping
PSS reduction ranges from 974 to 1,311 KiB. These remain per-process
measurements; they do not include all kernel/KVM allocations.

Host-global median `pages_shared` deltas ranged from 349 to 396, `pages_sharing`
from 16 to 18, and `ksmd` CPU ticks from 6 to 6 across points. Global counters
and CPU ticks may include unrelated host work. This is one host and one
synthetic workload with sequential trials; it does not establish a causal
whole-host density benefit or generalize to other workloads.
