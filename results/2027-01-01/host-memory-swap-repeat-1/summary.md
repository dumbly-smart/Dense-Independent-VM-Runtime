# Host memory not charged to a top-level cgroup

Status: **complete**; 12/12 probes completed.

Swap-aware preflight was enabled. This run requires at least 2 GiB physical
MemAvailable and at least 6 GiB combined MemAvailable plus SwapFree.
Peak swap used: 2,056,796 kB;
peak increase from start: 1,899,468 kB.
Swap-backed results are not directly comparable to RAM-only runs.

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

Detection limit (largest absolute idle-to-idle delta U): **186,302 kB**.

| Block | VMs | Window | Samples | Median U (kB) | U range (kB) | Delta U (kB) | Delta other top-level cgroups (kB) | Exceeds limit |
| ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: | --- |
| 1 | 8 | baseline VMs | 7 | 1,095,396 | 945,436 to 1,113,632 | -124,592 | -31,748 | no |
| 1 | 8 | restored clones | 98 | 1,231,544 | 1,142,976 to 1,307,116 | 11,556 | -31,980 | no |
| 1 | 16 | baseline VMs | 8 | 1,017,096 | 1,005,960 to 1,037,748 | -191,674 | -1,046 | yes |
| 1 | 16 | restored clones | 98 | 1,236,536 | 1,131,712 to 1,314,140 | 27,766 | -1,878 | no |
| 2 | 16 | baseline VMs | 7 | 1,027,060 | 951,208 to 1,085,604 | -212,698 | -14,298 | yes |
| 2 | 16 | restored clones | 98 | 1,284,010 | 1,191,968 to 1,445,712 | 44,252 | -12,954 | no |
| 2 | 8 | baseline VMs | 6 | 1,239,428 | 1,224,000 to 1,262,516 | -47,520 | 386 | no |
| 2 | 8 | restored clones | 98 | 1,296,504 | 1,088,308 to 1,360,492 | 9,556 | 936 | no |
| 3 | 8 | baseline VMs | 8 | 993,374 | 976,008 to 1,005,480 | -272,278 | -826 | yes |
| 3 | 8 | restored clones | 98 | 1,269,356 | 1,115,372 to 1,334,172 | 3,704 | -734 | no |
| 3 | 16 | baseline VMs | 7 | 1,111,228 | 1,072,316 to 1,127,192 | -150,794 | 2,226 | no |
| 3 | 16 | restored clones | 99 | 1,272,812 | 1,206,516 to 1,344,392 | 10,790 | 130 | no |
| 4 | 16 | baseline VMs | 7 | 1,146,752 | 1,088,660 to 1,213,488 | -96,144 | 860 | no |
| 4 | 16 | restored clones | 99 | 1,246,212 | 1,152,032 to 1,326,520 | 3,316 | -420 | no |
| 4 | 8 | baseline VMs | 8 | 1,063,634 | 1,061,344 to 1,065,644 | -46,956 | 990 | no |
| 4 | 8 | restored clones | 98 | 1,192,214 | 1,080,300 to 1,325,140 | 81,624 | 354 | no |
| 5 | 8 | baseline VMs | 7 | 1,097,704 | 1,096,528 to 1,101,356 | -40,996 | -1,396 | no |
| 5 | 8 | restored clones | 97 | 1,085,816 | 1,042,440 to 1,121,900 | -52,884 | -540 | no |
| 5 | 16 | baseline VMs | 6 | 1,158,962 | 1,156,908 to 1,163,572 | 18,142 | 2,636 | no |
| 5 | 16 | restored clones | 99 | 1,071,464 | 1,034,736 to 1,183,060 | -69,356 | 436 | no |
| 6 | 16 | baseline VMs | 7 | 979,128 | 974,184 to 982,272 | -253,056 | -688 | yes |
| 6 | 16 | restored clones | 103 | 1,345,936 | 1,149,684 to 2,054,488 | 113,752 | -2,976 | no |
| 6 | 8 | baseline VMs | 7 | 1,091,288 | 1,088,336 to 1,092,768 | 29,472 | 1,494 | no |
| 6 | 8 | restored clones | 99 | 1,069,544 | 1,047,428 to 1,208,024 | 7,728 | 1,530 | no |

Limits: U includes memory charged to the root cgroup, which has no `memory.current`,
so it is not memory charged to no cgroup. Unrelated host activity also moves U. A
delta below the detection limit is inconclusive, not evidence of zero cost.
