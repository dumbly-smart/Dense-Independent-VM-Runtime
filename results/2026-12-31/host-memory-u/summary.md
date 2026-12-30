# Host memory not charged to a top-level cgroup

Status: **complete**; 12/12 probes completed.

`U_uncharged_to_top_level_cgroups = (MemTotal - MemFree) - C`, shortened to U below,
where `C` sums `memory.current` over these direct children of `/sys/fs/cgroup`:

- `/sys/fs/cgroup/dev-hugepages.mount/memory.current`
- `/sys/fs/cgroup/dev-mqueue.mount/memory.current`
- `/sys/fs/cgroup/init.scope/memory.current`
- `/sys/fs/cgroup/proc-sys-fs-binfmt_misc.mount/memory.current`
- `/sys/fs/cgroup/sys-fs-fuse-connections.mount/memory.current`
- `/sys/fs/cgroup/sys-kernel-config.mount/memory.current`
- `/sys/fs/cgroup/sys-kernel-debug.mount/memory.current`
- `/sys/fs/cgroup/sys-kernel-tracing.mount/memory.current`
- `/sys/fs/cgroup/system.slice/memory.current`
- `/sys/fs/cgroup/user.slice/memory.current`

Delta U is the median U while all N VMs were alive minus the median U in the idle
window before that probe. Seconds trimmed from the start and end of each window: idle 2 and 2; baseline 1.5 and 0.2; clone 2 and 2.

Detection limit (largest absolute idle-to-idle delta U): **57,606 kB**.

| Block | VMs | Window | Samples | Median U (kB) | U range (kB) | Delta U (kB) | Delta other top-level cgroups (kB) | Exceeds limit |
| ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: | --- |
| 1 | 8 | baseline VMs | 8 | 736,326 | 733,056 to 740,300 | -115,458 | -5,578 | yes |
| 1 | 8 | restored clones | 96 | 840,758 | 779,100 to 921,344 | -11,026 | -6,240 | no |
| 1 | 16 | baseline VMs | 7 | 730,976 | 728,504 to 733,064 | -89,748 | -1,153,142 | yes |
| 1 | 16 | restored clones | 98 | 859,706 | 813,072 to 919,976 | 38,982 | -1,154,498 | no |
| 2 | 16 | baseline VMs | 8 | 791,222 | 732,192 to 801,520 | -54,866 | 284 | no |
| 2 | 16 | restored clones | 98 | 845,338 | 802,860 to 908,600 | -750 | 550 | no |
| 2 | 8 | baseline VMs | 7 | 928,744 | 919,604 to 938,504 | 52,868 | 12,376 | no |
| 2 | 8 | restored clones | 96 | 836,252 | 791,432 to 891,744 | -39,624 | 14,254 | no |
| 3 | 8 | baseline VMs | 6 | 917,448 | 882,856 to 919,636 | 95,154 | -1,674 | yes |
| 3 | 8 | restored clones | 95 | 1,013,812 | 888,220 to 1,094,228 | 191,518 | -3,318 | yes |
| 3 | 16 | baseline VMs | 9 | 763,432 | 745,444 to 765,932 | -84,524 | -27,660 | yes |
| 3 | 16 | restored clones | 99 | 875,640 | 839,880 to 962,060 | 27,684 | -135,440 | no |
| 4 | 16 | baseline VMs | 8 | 780,028 | 768,472 to 818,064 | -48,316 | -163,072 | no |
| 4 | 16 | restored clones | 98 | 860,492 | 797,096 to 928,012 | 32,148 | -160,682 | no |
| 4 | 8 | baseline VMs | 6 | 819,564 | 817,776 to 822,076 | -1,062 | -14 | no |
| 4 | 8 | restored clones | 96 | 842,988 | 781,384 to 951,436 | 22,362 | 1,062 | no |
| 5 | 8 | baseline VMs | 8 | 734,384 | 729,908 to 753,732 | -86,464 | 1,398 | yes |
| 5 | 8 | restored clones | 98 | 823,772 | 780,260 to 861,972 | 2,924 | 276 | no |
| 5 | 16 | baseline VMs | 7 | 743,204 | 731,820 to 744,028 | -49,384 | -37,044 | no |
| 5 | 16 | restored clones | 98 | 843,900 | 818,896 to 909,964 | 51,312 | -32,490 | no |
| 6 | 16 | baseline VMs | 8 | 967,356 | 908,320 to 990,724 | 117,162 | -37,628 | yes |
| 6 | 16 | restored clones | 99 | 879,388 | 840,584 to 959,996 | 29,194 | -38,084 | no |
| 6 | 8 | baseline VMs | 8 | 867,212 | 840,748 to 874,500 | 17,884 | -140 | no |
| 6 | 8 | restored clones | 97 | 923,756 | 865,676 to 1,045,176 | 74,428 | -808 | yes |

Limits: U includes memory charged to the root cgroup, which has no `memory.current`,
so it is not memory charged to no cgroup. Unrelated host activity also moves U. A
delta below the detection limit is inconclusive, not evidence of zero cost.
