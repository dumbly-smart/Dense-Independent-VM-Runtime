# Native host KSM divergence sweep

Status: **complete**. Points: 0%, 5%, 10%, 25%, 50%, 100%. Pairs per point: 3. Clones: 2.

Host KSM started at `0` and ended at `0`; restoration verified: `True`. Each point contains three per-pair result JSON records, medians, and ranges.

| Divergence | Median paired QEMU PSS reduction (KiB) | Range (KiB) | Median RAM-mapping PSS reduction (KiB) | Median `pages_sharing` delta |
| ---: | ---: | ---: | ---: | ---: |
| 0% | 5,813 | 4,966–5,889 | 1,307 | 17 |
| 5% | 5,688 | 5,581–6,059 | 1,197 | 16 |
| 10% | 5,487 | 4,682–5,546 | 1,270 | 17 |
| 25% | 5,398 | 5,394–5,835 | 961 | 16 |
| 50% | 5,461 | 5,444–5,630 | 1,150 | 17 |
| 100% | 5,761 | 5,658–6,012 | 1,370 | 17 |

The paired process-PSS difference stayed in a narrow band instead of growing
with divergence. `pages_sharing` also stayed near 16–17 pages. These signals do
not support attributing the several-MiB PSS gap to KSM; process-level or host
measurement differences remain plausible. The small three-pair samples are
sequential and not randomized. KSM counters are host-global. This sweep shows
no measurable divergence-dependent KSM benefit under this setup; it does not
prove KSM has no benefit in other workloads.
