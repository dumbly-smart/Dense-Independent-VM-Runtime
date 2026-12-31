# DenseVM

DenseVM starts independent Linux virtual machines from one running machine's
saved state. Each clone gets its own QEMU process, virtual CPUs, devices and
writable disk. The clones can read the same physical memory pages and disk
blocks until one of them writes. DenseVM measures how much memory and storage
that saves and checks whether a change in one guest is visible in another.

The research question is how closely this arrangement can reproduce ordinary
QEMU/KVM behavior as the machines diverge. The Rust CLI runs a conventional
baseline, builds a template, restores clones, drives guest workloads and saves
the measurements. The default experiment uses a small Linux guest designed to
make individual writes observable. A separate Alpine profile boots a root
filesystem, system services and a serial login prompt.

[Run the experiment](#run-the-two-clone-experiment) ·
[Read the measurements](#what-the-experiments-measured) ·
[Check the limits](#where-behavior-can-differ)

## What a virtual machine needs

The **host** is the physical computer and the Linux kernel managing its CPU,
RAM and storage. A **guest** is an operating system running inside a virtual
machine (VM). It boots its own kernel, schedules its own processes and talks
to devices through guest drivers. A guest process can ask its kernel for
memory or write to a filesystem without knowing how the host stores the data.

A **hypervisor** provides the guest's virtual hardware. In this project two
components work together.

- **QEMU** is a host process that builds the virtual machine. It creates the
  guest's RAM mappings, configures virtual devices and connects them to host
  resources such as a disk image or serial socket.
- **KVM** (Kernel-based Virtual Machine) is the Linux kernel interface that
  lets QEMU use hardware virtualization through `/dev/kvm`. A virtual CPU
  (vCPU) has its own registers and execution state. Guest instructions run
  on the host processor, with control returning to the host when an operation
  needs handling outside the guest.

Booting eight ordinary guests repeats the work of loading a kernel and
starting services eight times. Even if the guests use identical software,
they can populate separate RAM pages with the same bytes. A common disk image
can share storage, but a disk alone cannot tell a CPU which instruction to
execute next or a device which request was in progress.

DenseVM boots one guest to a known point, saves the state needed to continue
execution and makes that state the common starting point for multiple VMs.

```text
                       Frozen template
          memory.img     machine-state     base.qcow2
               |             |                  |
               |       restore into each        |
               |             |                  |
       +-------+-------------+------------------+-------+
       |                                                |
  QEMU process A                                   QEMU process B
  private RAM mapping                              private RAM mapping
  own vCPUs, devices, QMP and serial               own vCPUs, devices, QMP and serial
  clone-000.qcow2                                  clone-001.qcow2
```

The shared files supply initial contents. Each running machine has its own
live architectural state and its own place to store changes. The template
process exits before the clones start.

## How a running machine becomes a template

1. **Boot and establish a checkpoint.** QEMU backs guest RAM with a host file
   called `memory.img` using `memory-backend-file` with `share=on,readonly=off`.
   Guest writes populate the file through a shared mapping. DenseVM waits for
   a guest readiness marker and checks the initial RAM and disk values.
2. **Stop execution.** DenseVM sends `stop` over the QEMU Machine Protocol
   (QMP), a JSON command and event interface on a Unix socket. It checks
   `query-status` for `paused` before capturing the state. The guest's serial
   channel serves a different purpose. It lets the experiment ask the guest
   agent what it can actually read and write.
3. **Save the rest of the machine.** QEMU migration can save a running
   machine's state to a file and load it into another process. DenseVM checks
   for the experimental `x-ignore-shared` capability and enables it so the
   shared RAM can stay in `memory.img`. QEMU writes the remaining migration
   stream to `machine-state`. That stream carries state such as CPU registers,
   interrupt controllers and virtual devices in QEMU's own format.
4. **Seal the backing files.** DenseVM waits for migration to finish, shuts
   down the source QEMU, syncs the artifacts and makes the RAM file and
   `base.qcow2` read-only. It checks backing relationships and hashes. The
   files must stay intact while any clone depends on them.
5. **Restore each clone.** DenseVM creates a disk overlay and starts a new QEMU
   with a private mapping of the template RAM. It loads the migration stream
   through QMP, verifies the restore and resumes the guest. The guest prepares
   its identity before DenseVM connects a network adapter.

Migration requires compatible machine configurations. The probe uses
`pc-q35-11.1`, the host CPU model for KVM and a matching guest RAM size, vCPU
count and device layout across the checkpoint and its restores. Check the
capabilities of the actual QEMU executable before running the experiment.
[Checkpoint design](docs/design.md) · [QMP client](src/qmp.rs) ·
[Probe implementation](src/probe.rs)

## What happens when a clone writes

### RAM

A **page** is a unit of memory that the host kernel can map and protect.
Suppose A and B both read a guest physical page whose initial value is 42.
Their QEMU processes can have different host virtual addresses for that page
while both addresses refer to the same physical page in Linux's file cache.

DenseVM configures each clone's `memory-backend-file` with
`share=off,readonly=on,rom=off`. The file is opened read-only and the mapping
has private, writable semantics like Linux `MAP_PRIVATE`. The `rom=off`
setting lets the guest use the memory as writable RAM.

When A writes 99, the host gives its mapping a private copy of the page.
A reads 99. B still reads 42 from the original file-backed page. If B later
writes 17, it gets its own private page. This is **copy-on-write** (COW).

```text
Before either write                 After A writes 99

A ──┐                              A ─── private page [99]
    ├── template page [42]
B ──┘                              B ─── template page [42]
```

A single changed byte can make a whole page private. On the measured 4 KiB
page host, writing one byte in each of 8,192 different pages can make 32 MiB
private. Pages that a guest never touches may never become resident in its
QEMU process. Configured guest RAM describes capacity, so it takes a host
measurement to determine the actual physical footprint.
[Memory mapping and page estimates](docs/memory-map.md)

### Disk

The guest sees a block device. QEMU resolves its reads through the clone's
`qcow2` overlay and the backing image. If the overlay has no data for a
requested block, QEMU reads from the base. A write allocates space in that
clone's overlay. Subsequent reads there see the new data, while a sibling
can still read its own version or the original block.

The experiment checks the chain using `qemu-img info --backing-chain` and
checks guest-visible contents in both directions. The synthetic guest uses
a 64 MiB virtual disk. The Alpine guest writes a file on its ext4 filesystem.
For storage accounting, count the allocated base once and add each overlay's
own allocation. Image metadata and allocation granularity also consume space.
[A controlled qcow2 experiment](results/2026-12-26/disk-cow-controlled/README.md)
measured how overlay allocation grows with writes while checking that the
sibling and base retain their contents. It uses `qemu-io` and tests the disk
block layer separately from full guest behavior.
[Disk inspection](docs/disk-inspection.md)

### CPU, devices and identity

Every QEMU process restores an independent copy of the saved CPU and device
state. If A executes an instruction that changes a register, B has its own
registers. The host still schedules both guests' work. KVM executes guest
instructions using hardware virtualization, so there is no QEMU translated
instruction cache to reuse on this path.

A copied machine can start with the same hostname, random generator state and
network identifiers as its source. In an early experiment, migrating a saved
network card restored the template's MAC address over the address supplied at
launch. DenseVM now freezes the supported template without a network card.
It resumes the guest, supplies fresh entropy, requests a kernel random
generator reseed and sets the machine ID and hostname. It then hotplugs a
virtio network card through QMP and checks its MAC in QEMU and the guest.

QEMU exposes a **VM Generation ID** to signal that the guest has resumed
from an earlier state. DenseVM checks for distinct IDs across the template
and clones. The optional Alpine identity profile verifies SSH host key
rotation and DHCP client identifiers in transmitted packets. A Debian 13
identity profile also checks the SSH host keys sshd offers over guest loopback.
It also records the tested kernel's response to the generation change. An application
that keeps random state or secrets in memory needs its own refresh procedure.
[Network startup sequence](docs/clone-network-identity.md) ·
[Alpine guest profiles](examples/alpine/README.md)

## Run the two-clone experiment

Use an x86-64 Linux host with hardware virtualization enabled and permission
to open `/dev/kvm`. The default guest uses the running host's kernel release
and matching `virtio_net`, `net_failover` and `failover` modules. Install Rust
with Cargo, `qemu-system-x86_64`, `qemu-img`, `cpio`, `modinfo`, `file`,
`fincore` and `sha256sum`. QEMU must provide the machine type and migration
features described above. A recent recorded probe used QEMU 11.1.4 and Linux
6.18.68-1-lts.

From the repository root, build the CLI and inspect the host report.

```sh
cargo build
cargo run -- doctor
```

The diagnostic opens a stopped, diskless QEMU to query capabilities. Check
KVM access, the memory backend properties and `x-ignore-shared`. The live
probe also checks the guest kernel release and module versions. It searches
`/usr/lib/modules/<release>/vmlinuz`, `/boot/vmlinuz-<release>` and
`/boot/vmlinuz-linux`. Use `--kernel PATH` to select a different matching
image explicitly.

Choose a fresh output directory on a disk-backed filesystem. The probe
refuses to reuse an existing directory. The examples use `/tmp`. If yours
is a tmpfs, substitute a short path on a persistent filesystem throughout.
Files on tmpfs can keep consuming RAM after the VMs exit.

```sh
cargo run -- probe --count 2 --out /tmp/densevm-two
cargo run -- stats /tmp/densevm-two/result.json
cargo run -- inspect /tmp/densevm-two/clone-000.qcow2 disk
```

The default run uses one vCPU and 256 MiB of configured RAM per guest. Set
`--ram-mib` on either `probe` or `benchmark baseline` to choose a matching
guest size from 64 MiB through 8 GiB in 64 MiB steps. Use the same value for
matched baseline and clone runs. The probe's 32 MiB divergence buffer remains
fixed, so its fraction of guest RAM changes with this setting. Its available-
memory preflight uses a 2 GiB floor, a 512 MiB reserve, 44 MiB per QEMU VM, and
an additional allowance for extra vCPUs. The requirement grows with clone
count and configured guest RAM; increasing either does not authorize
overcommit. Before creating output, both probe and baseline also check free
disk space for 64 MiB per VM, the configured RAM file, and a 512 MiB reserve.
These are preflight estimates; filesystem quotas can be stricter than `df`.
The probe first boots two conventional
guests with independent disks and samples them at readiness. It then builds
the template and restores two clones. The guest agent verifies RAM and disk
isolation, and the probe checks that B still responds after A's QEMU process
is killed. The default also exercises guest out-of-memory behavior. Add
`--skip-guest-oom` for a run that omits that workload.

The probe stops the QEMU processes on exit and leaves the artifacts for
inspection. Look in `result.json` for the commands, versions, timings,
migration and isolation results, host memory samples and disk allocation.
The output directory also contains the template files, overlays and QEMU logs.
The [two-clone acceptance record](docs/milestone1.md) explains each check.

### Change one variable at a time

Each example below uses a new output directory.

```sh
# Run just the ordinary KVM baseline and save baseline.json.
cargo run -- benchmark baseline --count 4 --ram-mib 512 \
  --out /tmp/densevm-baseline-4
cargo run -- probe --count 4 --ram-mib 512 --out /tmp/densevm-clones-4

# Dirty 8 MiB of A's 32 MiB test buffer.
cargo run -- probe --out /tmp/densevm-a-8m --divergence-mib 8

# Dirty 25% of each clone's test buffer with independent random bytes.
cargo run -- probe --count 4 --out /tmp/densevm-all-25 \
  --divergence-percent 25 --divergence-all

# Pause idle guests with QMP, sample CPU time and resume them.
cargo run -- probe --out /tmp/densevm-park --park-idle

# Check a running sibling's timer while its peer is paused.
cargo run -- probe --out /tmp/densevm-timers --sibling-timer-isolation

# Check prerequisites for a paired KSM run without changing host settings.
experiments/ksm/run.sh --check-only
```

The baseline accepts 1–32 guests. The restore probe accepts 2–32 clones and
`--vcpus 1` through `--vcpus 4`. These are input ranges. The memory preflight
can reject a requested count. A third clone also allows a guest kernel panic
isolation check. The [divergence experiment](docs/divergence.md) describes
the sweep drivers and how to plot their results.

For an ordinary Linux userspace, follow the [Alpine preparation guide](examples/alpine/README.md)
and pass the prepared directory with `--guest DIR`. The `--range` option
requires this profile and at least three guests. For the Rust test suite
use `cargo test --all-targets`. The live KVM integration checks are opt-in.
The host-kernel module-release probe is also environment-dependent and is
ignored by default; run it on a host with matching `modinfo` data using the
specific filtered command below. GitHub Actions runs formatting, Rust tests,
Clippy, ShellCheck, and all eight Python experiment test suites.

```sh
# Run the opt-in KVM tests one at a time and save their raw reports.
mkdir -p "$HOME/densevm-tmp"
experiments/live-kvm/run-suite.sh \
  --out results/live-kvm-suite \
  --tmp-root "$HOME/densevm-tmp"

# Run the separate host-kernel module-release probe on a matching host.
cargo test all_mismatched_kernel_candidates_fail_before_output_creation -- --ignored
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
shellcheck $(find examples/alpine experiments -type f -name '*.sh' -print)
python3 -m unittest discover -s experiments/configurable_ram -p 'test_*.py'
python3 -m unittest discover -s experiments/cgroup -p 'test_*.py'
python3 -m unittest discover -s experiments/disk-cow -p 'test_*.py'
python3 -m unittest discover -s experiments/ksm -p 'test_*.py'
python3 -m unittest discover -s experiments/runtime-clone -p 'test_*.py'
python3 -m unittest discover -s experiments/template-tree -p 'test_*.py'
python3 -m unittest discover -s experiments/live-kvm -p 'test_*.py'
python3 -m unittest discover -s experiments/rtc -p 'test_*.py'
```

## How to read the measurements

A single host page can appear in several processes. Adding their resident
sizes counts that page once for every process that maps it. DenseVM collects
both process totals and the specific mapping of `memory.img` so you can see
which part of the footprint changed.

| Measurement | What it tells you |
| --- | --- |
| Configured RAM | Guest capacity. Eight 256 MiB guests expose 2 GiB of RAM in total. |
| RSS (resident set size) | Resident memory mapped by a process, including its full share of every shared page. |
| PSS (proportional set size) | A process's proportional share of resident pages. A 4 KiB page mapped by two processes contributes 2 KiB to each. |
| Private clean and dirty | Pages classified as private in `/proc/PID/smaps`. Growth in the template mapping's `Private_Dirty` is useful evidence of COW. |
| Shared clean and dirty | Pages the kernel classifies as shared at sampling time. These totals do not identify individual guest physical addresses. |
| File residency | `fincore` reports how much of the template file is resident in the host page cache, including pages no clone currently maps. |
| Cgroup v2 memory | `memory.current` and `memory.stat` report memory charged to an experimental scope, including file cache and some kernel and KVM allocations. |
| Disk allocation | The host space occupied by the backing image and overlays. The virtual disk size describes guest capacity. |

PSS includes QEMU's resident process overhead and can already include mapped
template pages. Adding the full file cache to PSS counts some pages twice.
Cgroup totals also overlap process PSS. Keep these views separate and compare
equivalent workloads at matching stages. For example, a baseline at readiness
and a clone after a large write answer different questions.

The optional [cgroup wrapper](docs/cgroup-memory-accounting.md) uses an
existing delegated memory controller. It records the baseline, clone startup
and post-write samples, plus peak and event counters when available. File
cache charges can depend on which process first touched a page. The scope
cannot account for every allocation elsewhere on the host.

## What the experiments measured

### Two guests and one private write

In the first two-clone run, each guest started with about 22 MiB of shared
RAM in the template mapping. A wrote to every page of its 32 MiB buffer.
A's private dirty mapping grew from 2,020 to 34,912 KiB. B's grew to
2,236 KiB and its original value was still readable. Each disk overlay grew
from 200,704 to 331,776 allocated bytes after its own guest write. B answered
after A was killed. [First probe and raw measurements](docs/first-probe.md)

The same run took 1,441 ms to reach two ordinary ready guests and 270 ms to
reach two restored clones. The second timing starts with a prepared template.
A first-use comparison must also include the cost of booting and freezing
that template.

### Four guests with KSM disabled

A later run used four one-vCPU guests, each with 256 MiB of RAM. It skipped
the guest OOM workload. The aggregate process PSS was lower for the clones,
and the increase after A's write was close to the size of the written buffer.

| Measurement | Ordinary VMs at readiness | Clones before the write | Clones after the write |
| --- | ---: | ---: | ---: |
| Total QEMU process PSS | 816,472 KiB | 181,847 KiB | 214,779 KiB |
| Template RAM mapping PSS | — | 37,369 KiB | 70,301 KiB |
| Template mapping private dirty memory | — | 10,576 KiB | 43,452 KiB |

These figures cover the QEMU processes. They exclude kernel and KVM overhead
and can omit part of the template file cache. [Four-clone result](results/2026-12-24/current-host-four-clone-README.md)

The configurable-RAM experiment repeated the comparison with two Alpine
identity clones at 128 MiB, 1 GiB and 2 GiB each. At 2 GiB per guest (4 GiB
configured total), baseline process PSS was 467,983 KiB and clone process PSS
was 133,035 KiB before a 32 MiB write. After the write, clone PSS was 165,556
KiB. The original samples exclude kernel/KVM memory and do not show a disk
saving: the two overlays allocated 68,493,312 bytes versus 43,393,024 bytes
for the baseline disks. A same-host repeat at 1 GiB measured 423,180 KiB
baseline PSS and 126,763 KiB clone PSS before divergence (159,625 KiB after).
See the
[raw results and full limits](results/2026-12-26/configurable-ram/README.md).

A separate four-clone run at 1 GiB per guest measured 858,090 KiB baseline
process PSS and 212,278 KiB clone PSS before divergence; clone PSS reached
245,398 KiB after A's 32 MiB write. In that one run, the four clone overlays
allocated less than the conventional disks. This remains process-level,
single-run evidence with kernel memory excluded.

An eight-clone run at 512 MiB per guest (4 GiB configured total) measured
1,651,711 KiB baseline process PSS and 366,770 KiB clone process PSS before
divergence. Clone PSS reached 399,748 KiB after A's 32 MiB write, and all eight
clones passed identity and isolation checks. The raw record and caveats are in
the [configurable-RAM report](results/2026-12-26/configurable-ram/README.md).

An eight-clone run at 128 MiB per guest (1 GiB configured total) measured
1,324,986 KiB baseline process PSS and 405,244 KiB clone PSS before divergence;
after A's 32 MiB write, clone PSS was 437,617 KiB. The clone PSS reductions
were 69% before and 67% after the write. This single QEMU-process sample
excludes KVM/kernel memory; the raw data and limits are in the same
[configurable-RAM report](results/2026-12-26/configurable-ram/README.md).

The 16-clone run used 128 MiB per guest (2 GiB configured total). Baseline
process PSS was 2,637,575 KiB, compared with 758,676 KiB for clones before the
write and 791,408 KiB afterward. The 16 clones passed identity and isolation
checks and resumed in 11.6 seconds. These are process measurements; the raw
report gives the kernel-memory and disk-allocation limits.

A separate current-host series repeated baseline-versus-clone measurements
twice each at 2, 4, 8, 16, and 32 guests, all with 128 MiB RAM. The median
baseline-to-clone process-PSS ratio rose from 3.07× at two guests to 4.52× at
32. The measured clone resume time excludes booting and freezing the template;
PSS excludes kernel/KVM memory. The disk-isolation probe writes a full 64 MiB
test region, so its allocated overlays do not measure idle storage savings.
See the [repeated density report and raw results](results/2026-12-26/density-repeat-recovered/README.md).

Two fresh cgroup-v2 scopes repeated the 16-guest comparison. Median
`memory.current` was 2.73 GB for ordinary VMs and 762 MB for clones; the clone
scope included 148 MB of charged file cache and 28 MB of charged kernel memory.
These are scoped cgroup charges from one host, not whole-host accounting.
`memory.peak` is cumulative over each scope's lifetime. See the
[cgroup result and limits](results/2026-12-26/cgroup-density-16/README.md).
Two 32-guest cgroup samples measured 5.45 GB at conventional readiness in both
runs, and 1.38 GB and 1.36 GB at clone readiness, with zero max/OOM events.
They are sequential, cache conditions differed, and they are not a capacity
limit. See the [32-guest result](results/2026-12-26/cgroup-density-32/README.md)
and the [repeat](results/2026-12-26/cgroup-density-32-repeat/README.md).

### Eight guests as they diverge

In a persistent-clone sweep, each of eight guests wrote independently to
a fraction of its 32 MiB buffer. At 100%, the workload wrote 256 MiB across
the eight guests. That is one eighth of their combined configured RAM.

| Fraction of each buffer written | 0% | 5% | 10% | 25% | 50% | 100% |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Increase in aggregate QEMU PSS (MiB) | 0.8 | 15.6 | 28.6 | 66.9 | 130.7 | 259.5 |
| Increase in template mapping private dirty memory (MiB) | 0.1 | 12.7 | 25.9 | 64.4 | 128.6 | 256.8 |

At each point, the runner stopped one clone and checked RAM and disk markers
in the seven survivors. Each point is a single sequential sample. The series
shows the cost of the writes in this workload and does not establish a
maximum VM count. [Persistent sweep and plot](results/kvm-recovery-2026-10-30/persistent-divergence-sweep/)

A current QEMU 11.1.4 probe repeated a related sweep twice at each point, with
only clone A writing the requested fraction of the same 32 MiB region. Median
QEMU-process PSS growth was 148, 1,792, 3,416.5, 8,364, 16,564, and 32,971.5
KiB at 0/5/10/25/50/100%; A's median template-mapping `Private_Dirty` growth
was 88, 1,754, 3,366, 8,300, 16,510, and 32,916 KiB. All twelve runs passed
RAM, disk, identity, template-integrity, and sibling-survival checks. The
min–max ranges cover only two sequential observations; they are not confidence
intervals, and process PSS excludes kernel/KVM allocations. See the
[two-repeat report and raw results](results/2026-12-26/eight-clone-current/README.md).

### What KSM adds

**Kernel Samepage Merging (KSM)** is an optional Linux scanner. It looks for
identical contents in eligible pages and can merge them, with later writes
making private copies again. Template COW starts with a common file. KSM can
find matching pages after separate allocations. Scanning takes CPU time and
deduplication can create timing side channels between guests.

The paired harness compares template COW alone with template COW plus KSM.
It records per-process KSM statistics where the kernel exposes them, along
with global counters and scanner CPU ticks. The harness checks the original
host setting and restores it after the experiment. [KSM method](docs/ksm-experiment.md)

The eight-clone cgroup sweep collected **36 matched pairs** across 0%, 5%,
10%, 25%, 50% and 100% of A's 32 MiB test buffer. Each point had three
control-first and three KSM-first pairs. For each arm, the experiment measured
the change in cgroup anonymous memory from conventional baseline to clone
startup. Subtracting the KSM arm's change from the control's gives a positive
value when the control grew more.

At 100%, the median difference was **23,552,000 bytes**, with an observed
range of 6,950,912–36,212,736 bytes. All six point medians were positive.
They did not consistently increase or decrease with divergence. The measure
captures charged anonymous memory on one host with a synthetic workload.
It cannot establish the total host savings from KSM.
[Six-point report, plot and raw data](results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-6x6/README.md)

## Persistent clones and template trees

The short probe manages a complete experiment. For a longer-lived VM,
`densevm clone start` uses a prepared schema-v4 generation manifest and a state
directory. The registry tracks the QEMU process, sockets and overlay. Stop
requests go to that clone's QMP endpoint. Reconciliation checks process
identity and socket reachability after a crash.

The template-tree experiment can turn a modified clone into a child
generation. It transfers the full guest RAM into a new file so the child's
private changes become part of its descendants' starting state. The disk
can retain a chain of backing images. The following example uses a completed
probe directory and a fresh child output path.

```sh
python3 experiments/template-tree/probe.py \
  --template-dir /tmp/densevm-two --out /tmp/densevm-child
cargo run -- validate template-tree /tmp/densevm-child
cargo run -- clone start vm01 --template /tmp/densevm-child/generation.json \
  --state-dir /tmp/densevm-state
cargo run -- memory-map clone vm01 --state-dir /tmp/densevm-state
cargo run -- clone stop vm01 --state-dir /tmp/densevm-state
cargo run -- inspect clone vm01 disk --state-dir /tmp/densevm-state
```

The live memory map reports allocation metadata from `/proc` without reading
guest contents. Template collection is explicit. DenseVM can plan removal
of an unreferenced leaf, check its artifacts and recover an interrupted
deletion from a journal. External references remain open questions. Power-loss
durability has only crash-simulated publisher evidence (dm-flakey, not real
power loss). [Clone lifecycle](docs/clone-lifecycle.md) ·
[Template generations and recovery](docs/template-tree.md)

## Where behavior can differ

| Area | Evidence and limits |
| --- | --- |
| CPU and interrupts | Two-vCPU runs checked separate register snapshots and independent writes to the local APIC task priority register and `IA32_TSC_AUX`. Other register writes, pending interrupts and precise delivery timing need further checks. |
| Time and parking | QMP parking reduced idle CPU use in the measured runs and nearly stopped guest clock progress. In repeated seven-second pauses, RTC alarms missed delivery in `host` and `rt` clock modes and fired after resume in `vm` mode. |
| Guest identity | The tested Alpine profile verified new SSH host keys and distinct BusyBox DHCP identities. The Debian 13 identity profile (2026-12-30, three probes) verified DHCP identity and the SSH host keys sshd offers over loopback. Other clients, other distributions and application secrets need separate validation. |
| Process and network isolation | The Alpine range used 20 targets and a separate guest on an intentionally shared Ethernet segment. Guest OOM, process isolation and survival after a target was killed were observed. Shared networking permits communication between guests. |
| Density | Synthetic runs cover 2, 4, 8, 16 and 32 clones at 128 MiB. The probe accepts up to 40 clones, subject to its RAM preflight; counts above 32 remain unmeasured until a matching run is recorded. Maximum density was not measured; workload, device state, page cache and host overhead determine the practical limit. |

See the [semantic differences table](docs/semantic-differences.md) for
individual claims and evidence. The [RTC experiments](docs/rtc-clock-experiment.md)
and [vCPU probes](docs/vcpu-register-state.md) give the detailed methods.
QEMU's software translator, TCG, has a separate baseline and
[feasibility study](docs/tcg-sharing-feasibility.md) on translation sharing.

## Repository guide

- [Project summary](docs/project-summary.md) gives the status, measured results, and limits on one page.
- [Explanation](explanation.md) walks through the concepts in more depth.
- [Architecture](architecture.md) maps the runtime and experiment components.
- [Research reports](reports.md) index the saved results, methods and limitations.
- [Progress](progress.md) and the [research diary](docs/progress.md) track open work.
- [Rust runtime](src/) contains the CLI, QMP client, launcher, registry and metrics.
- [Experiments](experiments/) contains guest code, runners, analysis and plots.
- [Results](results/) contains machine-readable measurements and experiment notes.
- [Contribution workflow](agents.md) describes how to extend the project.
