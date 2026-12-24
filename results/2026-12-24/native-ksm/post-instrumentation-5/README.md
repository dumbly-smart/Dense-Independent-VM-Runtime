# Repeated paired native KSM experiment

Status: **complete**; completed 5 of 5 requested pairs.

Host KSM run value: 0 before, 0 after; restoration verified: True.

Each trial runs a KSM-off control followed by the KSM-enabled arm. See `summary.json` for per-trial values and medians/ranges. The probe retains only machine-readable JSON in this directory; temporary RAM and disk artifacts are removed after each pair. KSM counters and ksmd CPU ticks are host-global, so unrelated host activity can affect them. A median is descriptive, not proof of causation.

## Measured process-level telemetry

| Metric (median; range across 5 pairs) | KSM-off control | KSM-enabled arm |
| --- | ---: | ---: |
| Clone summed PSS after probe (KiB) | 108,444 (107,964–108,712) | 102,772 (102,513–103,084) |
| Clone RAM mapping PSS after probe (KiB) | 30,872 (30,480–31,076) | 29,831 (29,553–30,150) |
| Clone process PSS reduction vs control (KiB) | — | 5,628 (5,240–5,989) |
| `/proc/PID/ksm_stat` clone `ksm_merging_pages` after (sum) | 0 | 774 (710–814) |
| Clone `KSM` smaps total after (KiB) | 0 | 3,076 (2,832–3,224) |
| Clone RAM-mapping `KSM` smaps after (KiB) | 0 | 2,412 (2,168–2,560) |
| Mergeable clone processes | 0/2 | 2/2 |
| Clone `ksm_process_profit` after (bytes; summed) | 0 | 3,082,048 (2,819,968–3,244,288) |
| Clone `ksm_rmap_items` after (summed) | 0 | 1,378 (1,364–1,404) |
| Conventional baseline `ksm_process_profit` (bytes; summed) | 0 | -1,076,352 (-1,094,400 to -1,063,552) |
| Conventional baseline `ksm_merging_pages` | 0 | 0 |
| Host-global `pages_shared` delta | 0 | 372 (342–391) |
| Host-global `pages_sharing` delta | 0 | 17 (16–17) |
| `ksmd` CPU ticks delta | 0 | 5 (5–6) |

This instrumentation confirms that the two KSM-eligible clone QEMU processes
had KSM-merged pages in all five KSM arms, while the control clone processes
had none. Their RAM mappings reported a median 2,412 KiB of KSM pages. The
conventional baseline QEMU processes were mergeable but had no merged pages;
their negative `ksm_process_profit` reflects KSM reverse-mapping metadata cost
without corresponding merged-page savings. Linux documents this process
profit as an approximate saved-bytes measure, not a whole-host accounting
result ([KSM documentation](https://docs.kernel.org/admin-guide/mm/ksm.html)).

The 5,628 KiB median clone-process PSS difference is broader than the 926 KiB
RAM-mapping PSS difference and is not a causal estimate of memory saved by
KSM. It includes the entire QEMU process and is sensitive to process state and
measurement timing. Host-global counter deltas cannot be attributed solely to
these QEMU processes, and process `ksm_stat` includes all eligible mappings in
each QEMU process. These results demonstrate KSM merging in the clone arm for
this synthetic workload; they do not establish a net host-memory benefit,
production density, or a benefit across divergence levels.
