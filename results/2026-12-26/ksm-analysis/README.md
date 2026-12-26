# KSM divergence-content cells: sign check and recomputation

This directory re-derives the KSM summary values from the raw per-trial files of
four existing results. No VM was run for it, and no source result was changed.

| Cell | Pairs | Pages written per clone | Content | Written by | Settle |
| --- | --- | --- | --- | --- | --- |
| `ksm-alpine-eight-clone-12` | 12 | 0 | none | none | 0 s |
| `ksm-content-random-100` | 6 | 8192 (32 MiB) | random | all clones | 60 s |
| `ksm-content-shared-25` | 6 | 2048 (8 MiB) | shared | all clones | 60 s |
| `ksm-content-shared-100` | 6 | 8192 (32 MiB) | shared | all clones | 60 s |

Every cell uses 8 clones per arm and 256 MiB guests. The divergence percentage is
a share of a 32 MiB test region, not of guest RAM: 100% is 12.5% of guest RAM.
The `ksm-content-random-100` README says "100% of guest RAM pages"; the raw files
(`divergence_region_bytes` 33554432, `ram_divergence_pages` 8192) do not support
that wording.

## Sign conventions

The formulas are in `experiments/ksm/repeat.py` (`summarize_trials`), using values
built by `experiments/ksm/summarize.py`. `experiments/cgroup/summarize_probe.py`
does not define any of these fields. "Before" and "after" are the snapshots on
either side of the divergence write. PSS values are sums over the 8 clones.

| Field | Formula | Meaning of a positive value |
| --- | --- | --- |
| `paired_after_pss_reduction_kib` | control PSS after - KSM PSS after | Favors KSM: the KSM arm had lower PSS |
| `paired_after_ram_mapping_pss_reduction_kib` | the same, for the guest-RAM mapping only | Favors KSM |
| `with_ksm_process_ksm_merging_pages_after` | KSM arm only: sum of `ksm_merging_pages` after; nothing is subtracted | More pages take part in merging. It is not a count of pages saved |
| `ksm_pss_delta_kib` | KSM arm only: PSS after - PSS before | PSS grew across the write. **Not** a benefit, and not a comparison with control |
| `ksm_pages_shared_delta` | KSM arm only: host `pages_shared` at probe end - at probe start | More distinct merged pages are held. It is not a count of pages saved |

`ksm_pss_delta_kib` must be read next to `control_pss_delta_kib`, the same
difference in the control arm. The `pages_shared` counter is host-global, and its
end value is read after later probe steps, including killing clone A and
crashing another guest. It is not taken at the "after" snapshot.

## Recomputed values

Median (min to max). KiB unless stated.

| Field | alpine, 0 pages | random-100 | shared-25 | shared-100 |
| --- | --- | --- | --- | --- |
| `paired_after_pss_reduction_kib` | 22242.5 (21103 to 23226) | 34031.5 (31226 to 35532) | 91944.5 (87869 to 97723) | 264325 (256221 to 268297) |
| `paired_after_ram_mapping_pss_reduction_kib` | 6526.5 (5039 to 8040) | 15436 (12322 to 16571) | 73204.5 (69101 to 78602) | 245576.5 (237283 to 249648) |
| `with_ksm_process_ksm_merging_pages_after` (pages) | 2638 (2226 to 2971) | 5385.5 (5356 to 5640) | 21706 (21468 to 21823) | 70896.5 (70014 to 71006) |
| `ksm_pss_delta_kib` | -1651 (-4000 to -276) | 262747.5 (262572 to 266579) | 8506.5 (8274 to 12715) | 33236 (32752 to 40791) |
| `control_pss_delta_kib` | 92 (44 to 251) | 262483.5 (262220 to 263565) | 65382.5 (65331 to 65721) | 262323.5 (262264 to 262644) |
| `ksm_pages_shared_delta` (pages) | 560.5 (507 to 608) | 760 (733 to 764) | 2787 (2748 to 2796) | 8928 (8821 to 8975) |

Fields defined only in `analyze.py` (prefix `extra_` in the files):

| Field | alpine, 0 pages | random-100 | shared-25 | shared-100 |
| --- | --- | --- | --- | --- |
| RAM-mapping PSS reduction already present before the write | 5603.5 (4323 to 6627) | 15853 (15548 to 16664) | 16303 (15658 to 21631) | 16522 (15430 to 20440) |
| Change in that reduction, after - before | 1085.5 (341 to 1860) | -237 (-4211 to -93) | 57097.5 (52700 to 57229) | 229020 (221701 to 229208) |
| PSS reduction outside the RAM mapping, after | 16055 (13997 to 16531) | 18609 (18555 to 18961) | 18825 (18598 to 19121) | 18795.5 (18606 to 19186) |
| KSM-backed memory outside the RAM mapping, KSM arm, after | 2004 (1848 to 2324) | 2656 (all trials) | 2656 (all trials) | 2656 (all trials) |

## What each cell shows

In all 30 pairs the KSM arm had lower summed PSS after the write step, both in
total and for the RAM mapping alone.

* **Alpine, 0 pages.** Nothing was written, and PSS was still lower with KSM. The
  RAM-mapping part is about 6.4 MiB across 8 clones. KSM-arm PSS fell slightly
  between the two snapshots in all 12 trials, while control stayed nearly flat.
* **Random content, 100% of the region.** PSS grew by about 256 MiB in both arms.
  The RAM-mapping reduction of about 15 MiB was already there before the write and
  was slightly smaller afterwards in all 6 pairs. These data show no added saving
  from KSM on the random pages.
* **Shared content, 25% of the region.** PSS grew by about 64 MiB in control and
  about 8 MiB with KSM. The RAM-mapping reduction grew by about 56 MiB across the
  write.
* **Shared content, 100% of the region.** PSS grew by about 256 MiB in control and
  about 32 MiB with KSM. The RAM-mapping reduction grew by about 224 MiB across
  the write.

The shared workload writes the same bytes at the same page index in every clone,
apart from the first page. It is built to be mergeable, so these two cells show
what KSM can do with identical pages, not what a real guest workload would save.

**The total PSS reduction is not all merged pages.** Between about 14 and 19 MiB of
it lies outside the guest-RAM mapping, where the KSM arm has only about 2 to 3 MiB of
KSM-backed memory. The KSM arm's cgroup also held less anonymous huge-page memory
(`anon_thp`) in every pair, but these runs do not isolate the cause. The
RAM-mapping field is the narrower measure of the effect on guest RAM.

## Match with `summary.json`

`compare_summary.py` compared 144 values: the median, minimum, maximum, count, and
per-trial list of seven fields, plus the arm-order counts, in four cells. There
were **0 mismatches** (`summary-comparison.json`). The seven fields are the six in
the first table of values and `ksm_pages_sharing_delta`. This checks the
arithmetic. It does not check the probe's own measurements.

## Balance and state checks

| Check | alpine | random-100 | shared-25 | shared-100 |
| --- | --- | --- | --- | --- |
| Control-first / KSM-first | 6 / 6 | 3 / 3 | 3 / 3 | 3 / 3 |
| Host KSM `run` recorded as 0 before, after each arm, and at exit | 12 of 12 | 6 of 6 | 6 of 6 | 6 of 6 |
| `run` was 0 in the control result and 1 in the KSM result | 12 of 12 | 6 of 6 | 6 of 6 | 6 of 6 |
| All control-arm KSM values are zero | 12 of 12 | 6 of 6 | 6 of 6 | 6 of 6 |

Arm order was read from the order of result paths in each `runner.log`, and it
agrees with `run-status.json` and `preflight.json` in every trial. The control-arm
check covers KSM memory and merging pages for the baseline VMs and for the clones
at both snapshots, plus the host `pages_shared` and `pages_sharing` counters. The
`run` value was sampled at those points, not watched continuously. The source
directories' own `SHA256SUMS` files also verified.

## Limits

* One host, one kernel, one QEMU version, and a synthetic Alpine guest.
* 8 clones per arm. Six pairs per content cell, and 12 in the Alpine cell. The
  ranges are observed minima and maxima, not confidence intervals.
* The random-100 and shared-100 cells differ in content **and** in divergence path.
  Random pages are read from `/dev/urandom`. Shared pages are generated in the
  guest process, and every clone except A then rewrites the first byte of the
  region. The cells also ran one after the other, not interleaved. They are not a
  clean comparison of content alone.
* The Alpine cell also has a different guest image and no settle time, so it is
  not a 0% point for the other cells.
* Shared content was measured at two levels only. The value is higher at 100% than
  at 25%, but two points do not establish a monotonic trend.
* KSM counters are host-global. PSS covers the QEMU processes only; it leaves out
  most kernel and KVM memory, including KSM's own metadata. These results do not
  show whole-host savings or a density gain.
* CPU cost and side-channel exposure were not analyzed here.

## Reproduce

From this directory:

```sh
python3 -I -B analyze.py          # raw trial files -> analysis.json, analysis.csv
python3 -I -B compare_summary.py  # analysis.json against each summary.json
sha256sum -c SHA256SUMS
```

`analyze.py` does not open `summary.json` or `comparison.json`.
