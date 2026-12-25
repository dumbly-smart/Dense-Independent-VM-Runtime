# Configurable guest RAM and Alpine identity proof

## Method

Both `densevm probe` and `densevm benchmark baseline` now accept `--ram-mib`.
The accepted values are 64 through 8192 MiB in 64 MiB steps; the default stays
256 MiB. The probe keeps its 2 GiB available-memory floor and scales its
calculated budget with configured RAM. The records below cover 2 guests at 128
MiB, 1,024 MiB, and 2,048 MiB per guest; 4 guests at 1,024 MiB; 8 guests at
128 MiB and 512 MiB; and 16 guests at 128 MiB. The 2-guest 1,024 MiB case has
one repeat, and the 16-guest 128 MiB case has three repeats.

For sequential repeats of one configuration, use the bounded runner from the
repository root after building DenseVM:

```sh
cargo build
python3 -m experiments.configurable_ram.repeat \
  --guest /path/to/alpine-identity-fixture \
  --count 16 --ram-mib 128 --repeats 3 --skip-guest-oom \
  --out /tmp/densevm-16x128-repeats
```

The runner rechecks the probe's memory budget and a per-run disk budget before
each repetition. The disk estimate reserves 64 MiB per VM, the configured RAM
file size, and 256 MiB for fixed artifacts. It stops when either budget is
insufficient and writes each raw `result.json`, a combined `summary.json`, and
one command/output log per run. DenseVM now detects quota-enabled output mounts
and refuses them because it cannot measure the caller's remaining quota; this
prevents a known per-user quota from passing only the `df` check. The guard
cannot predict later filesystem exhaustion or quota changes from other
writers. The command shown
matches this report's three post-change repetitions except for the chosen
output path. The summary includes min, median, and max for each measured
aggregate across successful repetitions.

The runner's nine unit tests passed, and an end-to-end one-repeat smoke with
two 128 MiB clones passed its memory gate (3,362,524 KiB available,
2,097,152 KiB required), completed the QEMU probe, and wrote aggregate
measurements and verification flags. The runner marks a missing result as a
failure and writes an in-progress summary before starting each subprocess.
Its saved summary is
[here](repeat-runner-smoke-summary.json). This smoke validates the runner path;
it is not included as another density sample above.

The guest fixture was Alpine 3.24.2 with BusyBox `udhcpc`, OpenSSH
`10.3_p1-r2`, and `apk-tools-static` `3.0.15-r0`. Its kernel matched host
release `6.18.68-1-lts`. QEMU was 11.1.4. For the 128 MiB run, `MemAvailable`
was 6,116,092 KiB and the gate required 2,097,152 KiB. For the 2,048 MiB
run, it was 9,464,368 KiB and the gate required 4,718,592 KiB.

Commands:

```sh
cargo run -- benchmark baseline --count 1 --ram-mib 128 \
  --out /tmp/densevm-baseline-ram128
cargo run -- probe --guest /path/to/alpine-identity-fixture \
  --count 2 --ram-mib 128 --skip-guest-oom \
  --out /tmp/densevm-identity-ram128
cargo run -- probe --guest /path/to/alpine-identity-fixture \
  --count 2 --ram-mib 1024 --skip-guest-oom \
  --out /tmp/densevm-identity-ram1024
cargo run -- probe --guest /path/to/alpine-identity-fixture \
  --count 2 --ram-mib 2048 --skip-guest-oom \
  --out /tmp/densevm-identity-ram2048
cargo run -- probe --guest /path/to/alpine-identity-fixture \
  --count 4 --ram-mib 1024 --skip-guest-oom \
  --out /tmp/densevm-identity-ram1024-count4
cargo run -- probe --guest /path/to/alpine-identity-fixture \
  --count 8 --ram-mib 512 --skip-guest-oom \
  --out /tmp/densevm-identity-ram512-count8
cargo run -- probe --guest /path/to/alpine-identity-fixture \
  --count 16 --ram-mib 128 --skip-guest-oom \
  --out /tmp/densevm-identity-ram128-count16
```

The one-VM baseline command verified that QEMU received `-m 128M` and reached
`READY` in 2,410 ms. The clone runs verified each clone's identity and
DHCP client identifiers, SSH host-key rotation, VMGenID-triggered kernel RNG
reseed events, RAM and disk isolation, backing integrity, unchanged template
RAM, and clone B's continued operation after clone A was killed. The separate
guest OOM workload was skipped in every run.

The clone results record the selected `-m` size on each QEMU process and the
same size on the shared RAM backend. Fixture provenance is saved in
[`alpine-fixture-metadata.json`](alpine-fixture-metadata.json). Inputs were
pinned as follows:

| Input | SHA-256 |
| --- | --- |
| Alpine 3.24.2 minirootfs archive | `c5ca053cfe1d85c5b96dff8b9bc57045f7f184a30ffb6b65776409ca90388677` |
| `apk-tools-static` 3.0.15-r0 | `faa51811a01dac892d233192b8e11c56795f93aa97ddf1f7642e93146e358e99` |
| Built guest kernel | `e1d8a4077ebd6920733e9e92110addf5cd2f37f383fc38295bff94f311b426e2` |
| Built guest disk | `6e515102ee8b990a7f5d9d19709f4b2924a893873e9a08609497191d048d930e` |

## RAM and clone-count measurements

Each run measured the conventional baseline at readiness and the restored
clones before deliberate divergence. Both use QEMU 11.1.4/KVM on Linux
`6.18.68-1-lts`.

| RAM per guest | Clones | Configured RAM total | Conventional aggregate QEMU PSS | Clone PSS before write | Clone PSS after A writes 32 MiB | Baseline disk allocation | Clone overlay allocation |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 128 MiB | 2 | 256 MiB | 342,937 KiB | 139,733 KiB | 172,279 KiB | 43,393,024 B | 69,083,136 B |
| 1,024 MiB | 2 | 2,048 MiB | 431,827 KiB | 130,839 KiB | 163,619 KiB | 43,393,024 B | 68,493,312 B |
| 2,048 MiB | 2 | 4,096 MiB | 467,983 KiB | 133,035 KiB | 165,556 KiB | 43,393,024 B | 68,493,312 B |
| 1,024 MiB | 4 | 4,096 MiB | 858,090 KiB | 212,278 KiB | 245,398 KiB | 86,786,048 B | 69,681,152 B |
| 512 MiB | 8 | 4,096 MiB | 1,651,711 KiB | 366,770 KiB | 399,748 KiB | 173,572,096 B | 72,581,120 B |
| 128 MiB | 8 | 1,024 MiB | 1,324,986 KiB | 405,244 KiB | 437,617 KiB | 173,572,096 B | 72,581,120 B |
| 128 MiB | 16 | 2,048 MiB | 2,637,575 KiB | 758,676 KiB | 791,408 KiB | 347,144,192 B | 77,332,480 B |

Before divergence, clone process PSS was 59%, 70%, and 72% lower than the
conventional baseline at 128 MiB, 1,024 MiB, and 2,048 MiB per guest. After A
wrote the fixed 32 MiB test buffer, the respective reductions were 50%, 62%,
and 65%. These are one-run process-PSS comparisons; PSS excludes KVM and other
kernel memory. At 2,048 MiB per guest (4 GiB configured total), the template
RAM file had 191,868 KiB resident before the write. The guest configuration
does not translate to a claim that all 4 GiB fit in 133 MiB. Overlay allocation
exceeded ordinary baseline disks in each of the three two-clone samples, so
those runs showed no disk-space saving.

The separate four-guest, 1 GiB run measured 8,670,700 KiB available against a
4,718,592 KiB preflight requirement. Process PSS was 75% lower before and 71%
lower after A's write than the four-VM baseline. The template RAM file had
173,360 KiB resident. Clone overlays allocated 19.7% less than the four
baseline disks in this one run; this does not establish a general disk-space
benefit.

The eight-guest, 512 MiB run measured 7,463,596 KiB available against a
4,718,592 KiB preflight requirement. Aggregate clone PSS was 78% lower before
and 76% lower after A's write than the conventional baseline. The template
RAM file had 169,008 KiB resident and the clones resumed in 6,058 ms. The eight
overlays allocated 58.2% less than the baseline disks in this sample; workload
and filesystem effects still prevent treating that single comparison as a
general storage guarantee.

The two-clone, 1,024 MiB case was repeated under the revised preflight. It
measured 3,736,492 KiB available against 2,711,552 KiB required. Conventional
QEMU-process PSS was 423,180 KiB; clone PSS was 126,763 KiB before and 159,625
KiB after A's write. Both clones passed identity, DHCP, SSH host-key, VMGenID,
RAM/disk, template-integrity, and sibling-survival checks. Clone startup took
1,702 ms and the template file had 175,324 KiB resident. The overlays again
allocated more than the conventional disks. This is one same-host sequential
repeat; raw JSON is [here](two-clone-identity-1024m-repeat-1.json).

An additional eight-guest run at 128 MiB each measured 4,532,364 KiB available
against a 2,097,152 KiB requirement. Baseline QEMU-process PSS was 1,324,986
KiB; clone PSS was 405,244 KiB before and 437,617 KiB after A's write, 69% and
67% below baseline respectively. The template file had 130,944 KiB resident,
and clone startup took 6,362 ms. All eight clones passed identity, DHCP,
VMGenID, RAM/disk, template-integrity, and sibling-survival checks. Overlay
allocation was 58.2% below baseline disk allocation in this sample. Raw JSON:
[eight-clone 128 MiB result](eight-clone-identity-128m.json).

The sixteen-guest, 128 MiB run measured 5,604,140 KiB available against a
2,621,440 KiB preflight requirement. Aggregate clone PSS was 71% lower before
and 70% lower after A's write than the conventional baseline. All sixteen
DHCP identifiers were unique. The clones resumed in 11,599 ms and their
overlays allocated 77.7% less than baseline disks in this sample.

The 16-guest case was repeated three times after tightening the preflight.
All three runs passed identity, DHCP, SSH host-key, VMGenID, RAM/disk,
template-integrity, and sibling-survival checks. Each had a 3,342,336 KiB
preflight requirement and enough `MemAvailable` to pass it.

| Repeat | Available at start | Baseline QEMU PSS | Clone QEMU PSS before / after write | Clone resume time | Raw JSON |
| ---: | ---: | ---: | ---: | ---: | --- |
| 1 | 5,923,960 KiB | 2,637,504 KiB | 740,861 / 773,512 KiB | 12,172 ms | [result](sixteen-clone-identity-128m-repeat-1.json) |
| 2 | 6,186,300 KiB | 2,638,107 KiB | 733,356 / 766,071 KiB | 12,888 ms | [result](sixteen-clone-identity-128m-repeat-2.json) |
| 3 | 4,837,300 KiB | 2,637,465 KiB | 781,910 / 814,173 KiB | 13,290 ms | [result](sixteen-clone-identity-128m-repeat-3.json) |

Across these three same-host sequential runs, median baseline PSS was
2,637,504 KiB, median clone PSS was 740,861 KiB before and 773,512 KiB after
the 32 MiB A-only write, and median clone resume time was 12,888 ms. Template
file residency was 130,944 KiB in every run. These repeated samples show
short-term repeatability on this host and fixture, not independent-host
replication or a whole-host density claim.

The earlier sixteen-guest measurement used the then-current 2,621,440 KiB
gate. The repeat used the revised formula: 16 × (128 MiB guest RAM + 44 MiB
per-VM allowance) + 512 MiB reserve = 3,264 MiB, or 3,342,336 KiB. This keeps
the saved records explicit about which preflight policy each run exercised.

## 32-clone capacity gate

A 32-clone, 128 MiB request was checked on 2026-12-26 after the preflight
update. The runner saw 2,753,816 KiB `MemAvailable` against 6,160,384 KiB
required and refused before launching DenseVM. This is a safe resource refusal,
not a 32-clone capacity measurement. The raw gate summary is
[here](32x128-preflight-blocked.json).

### Post-refactor validation

The QEMU launch-configuration refactor was followed by a live 2-clone, 128 MiB
probe. Its disk preflight passed with 1,705,132,032 bytes reported available
against 805,306,368 required, but `qemu-img convert` later failed while writing
`baseline-001.qcow2` with `Disk quota exceeded`. `/tmp` is a `tmpfs` mounted
with `usrquota`; the installed tools did not expose the remaining per-user
quota. The probe stopped without leaving a QEMU process and produced no guest,
sharing, or isolation measurements. Partial files remain under
`/tmp/densevm-launch-config-2x128`. This demonstrates that the current `df`
preflight at that time could not prevent quota-limited mid-run failures. The
Rust preflight now detects the `/tmp` `usrquota` mount and refuses before
creating its output directory. Exact evidence for the failure and corrected
refusal is [here](post-launch-config-quota-failure.json) and
[here](quota-preflight-refusal.json).

The same probe then ran on the workspace's ext4 filesystem, which has no
`usrquota` mount option and had 89.5 GB available. Both clones resumed and
passed RAM/disk isolation, unique MAC, machine ID, VMGenID, DHCP identity,
backing verification, unchanged template RAM, and clone-B survival after
clone-A kill and guest reboot. Baseline two-VM PSS was 344,266 KiB; clone PSS
was 138,527 KiB before and 171,300 KiB after A's 32 MiB write. Clone startup
took 1,165 ms and the 128 MiB template RAM file was fully resident. Disk
overlays allocated 69,025,792 bytes versus 43,401,216 bytes for baseline disks,
so this run showed no disk saving. It verifies the launch-config refactor on
the tested host; PSS still omits KVM and other kernel memory. Raw output:
[post-refactor 2-clone result](post-launch-config-2x128.json).

Two more sequential ext4 runs passed the repeat runner's memory and disk
gates. All three post-refactor runs passed identity, DHCP, SSH key, VMGenID,
RAM/disk isolation, template integrity, and sibling-survival checks.

| Repeat | MemAvailable at start | Baseline PSS | Clone PSS before / after A write | Clone resume time |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 3,233,656 KiB | 344,266 KiB | 138,527 / 171,300 KiB | 1,165 ms |
| 2 | 3,378,864 KiB | 344,314 KiB | 137,058 / 169,813 KiB | 933 ms |
| 3 | 3,667,392 KiB | 343,877 KiB | 134,846 / 167,542 KiB | 724 ms |

Across the three runs, median conventional PSS was 344,266 KiB; median clone
PSS was 137,058 KiB before and 169,813 KiB after A's 32 MiB write; median
clone resume time was 933 ms. The 128 MiB RAM file was fully resident in each
run. The clones' disk overlays allocated 69,025,792 bytes in every run versus
43,401,216 bytes for the two baseline disks. These are three sequential
same-host process-PSS measurements, not whole-host memory accounting or a
general disk-savings claim. See the [repeat summary](post-launch-config-repeats-summary.json),
[run 1](post-launch-config-repeat-1.json), and
[run 2](post-launch-config-repeat-2.json).

## Limits

PSS excludes KVM and other kernel memory. `smaps` totals do not identify
individual guest-physical pages. Template file residency overlaps with process
PSS accounting, so the values must not be added as if they were disjoint
physical allocations. The two-clone overlay samples allocated more than their
baseline disks; the four-, eight-, and sixteen-clone samples allocated less.
These are workload-specific runs, not a general disk-space claim. RAM and
disk mutations remained isolated.

A one-VM 64 MiB baseline attempt timed out before `READY`; therefore the
supported CLI minimum is not a guarantee that every guest boots at that size.
The 128 MiB sample is the lowest successful setting measured here.

Raw machine-readable outputs:

- [`baseline-128m.json`](baseline-128m.json)
- [`two-clone-identity-128m.json`](two-clone-identity-128m.json)
- [`two-clone-identity-1024m.json`](two-clone-identity-1024m.json)
- [`two-clone-identity-2048m.json`](two-clone-identity-2048m.json)
- [`four-clone-identity-1024m.json`](four-clone-identity-1024m.json)
- [`eight-clone-identity-512m.json`](eight-clone-identity-512m.json)
- [`eight-clone-identity-128m.json`](eight-clone-identity-128m.json)
- [`sixteen-clone-identity-128m.json`](sixteen-clone-identity-128m.json)
- [`sixteen-clone-identity-128m-repeat-1.json`](sixteen-clone-identity-128m-repeat-1.json)
- [`sixteen-clone-identity-128m-repeat-2.json`](sixteen-clone-identity-128m-repeat-2.json)
- [`sixteen-clone-identity-128m-repeat-3.json`](sixteen-clone-identity-128m-repeat-3.json)
- [`two-clone-identity-1024m-repeat-1.json`](two-clone-identity-1024m-repeat-1.json)
- [`32x128-preflight-blocked.json`](32x128-preflight-blocked.json)
- [`post-launch-config-quota-failure.json`](post-launch-config-quota-failure.json)
- [`quota-preflight-refusal.json`](quota-preflight-refusal.json)
- [`post-launch-config-2x128.json`](post-launch-config-2x128.json)
- [`post-launch-config-repeats-summary.json`](post-launch-config-repeats-summary.json)
- [`post-launch-config-repeat-1.json`](post-launch-config-repeat-1.json)
- [`post-launch-config-repeat-2.json`](post-launch-config-repeat-2.json)
- [`post-launch-config-repeat-1.log`](post-launch-config-repeat-1.log)
- [`post-launch-config-repeat-2.log`](post-launch-config-repeat-2.log)
- [`repeat-runner-smoke-summary.json`](repeat-runner-smoke-summary.json)
