# Repeated paired native KSM experiment

Status: **complete**; completed 3 of 3 requested pairs.

Host KSM run value: 0 before, 0 after; restoration verified: True.

Each pair used eight 256 MiB synthetic-initramfs clones with zero requested
divergence. QEMU was 11.1.4, Linux was 6.18.68-1-lts, and the host page size
was 4 KiB. Each trial runs a KSM-off control followed by the KSM-enabled arm.
Only machine-readable JSON is retained; temporary RAM and disk artifacts are
removed after each pair. KSM counters and `ksmd` CPU ticks are host-global, so
unrelated host activity can affect them.

## Measured results

Values are medians and ranges across three sequential pairs. PSS reductions
are control minus KSM-arm summed clone PSS after the probe. They are process
measurements, not causal estimates of net host savings.

| Metric | Median (range) |
| --- | ---: |
| Control summed clone PSS after (KiB) | 321,058 (317,563–321,353) |
| KSM-arm summed clone PSS after (KiB) | 294,466 (294,310–294,766) |
| Paired clone-process PSS reduction (KiB) | 26,587 (23,097–26,748) |
| Control RAM-mapping PSS after (KiB) | 46,839 (46,599–46,928) |
| KSM-arm RAM-mapping PSS after (KiB) | 38,780 (38,482–38,832) |
| Paired RAM-mapping PSS reduction (KiB) | 8,096 (8,059–8,117) |
| Clone-process `ksm_merging_pages` after (sum) | 3,158 (3,086–3,256) |
| Clone-process `KSM` smaps total after (KiB) | 12,208 (12,084–12,712) |
| Clone RAM-mapping `KSM` after (KiB) | 9,552 (9,340–10,056) |
| Clone-process `ksm_process_profit` after (bytes; sum) | 12,583,296 (12,288,512–12,977,472) |
| Clone-process `ksm_rmap_items` after (sum) | 5,498 (5,496–5,611) |
| Mergeable clone processes | 8/8 in every KSM arm |
| Host-global `pages_shared` delta | 476 (455–523) |
| Host-global `pages_sharing` delta | 2,266 (2,228–2,337) |
| `ksmd` CPU ticks delta | 31 (26–33) |

KSM merged pages in all eight clone processes in each KSM arm. The KSM-arm
conventional baseline processes were also marked mergeable (8/8), but showed
zero merged pages and median `ksm_process_profit` of -4,331,776 bytes. This is
process-level evidence of KSM metadata cost without merged-page benefit in
those baseline processes.

The KSM arm had lower measured clone PSS in all three pairs. The median
RAM-mapping PSS difference was 8,096 KiB, close in scale to the 9,552 KiB of
KSM pages reported across clone RAM mappings. These are different accounting
views and do not prove that KSM alone caused the whole PSS difference. The
host-global `pages_sharing` delta was substantial but includes all KSM work on
the host, including mergeable conventional baseline QEMUs and unrelated
processes. Cgroup and complete kernel/KVM memory accounting were not collected
for this experiment. The result supports clone-process merging at eight
clones; it does not establish a general whole-host density gain.
