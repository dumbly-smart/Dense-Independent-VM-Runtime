# Configurable guest RAM and Alpine identity proof

## Method

Both `densevm probe` and `densevm benchmark baseline` now accept `--ram-mib`.
The accepted values are 64 through 8192 MiB in 64 MiB steps; the default stays
256 MiB. The probe keeps its 2 GiB available-memory floor and scales its
calculated budget with configured RAM. The records below use 128 MiB and
1,024 MiB per guest.

The guest fixture was Alpine 3.24.2 with BusyBox `udhcpc`, OpenSSH
`10.3_p1-r2`, and `apk-tools-static` `3.0.15-r0`. Its kernel matched host
release `6.18.68-1-lts`. QEMU was 11.1.4. At probe start, `MemAvailable` was
6,116,092 KiB and the gate required 2,097,152 KiB.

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
```

The one-VM baseline command verified that QEMU received `-m 128M` and reached
`READY` in 2,410 ms. The two-clone runs verified both clone identities and
DHCP client identifiers, SSH host-key rotation, VMGenID-triggered kernel RNG
reseed events, RAM and disk isolation, backing integrity, unchanged template
RAM, and clone B's continued operation after clone A was killed. The separate
guest OOM workload was skipped in both runs.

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

## Two-clone measurements at two sizes

Each run measured the conventional baseline at readiness and the restored
clones before deliberate divergence. Both use QEMU 11.1.4/KVM on Linux
`6.18.68-1-lts`.

| RAM per guest | Configured clone RAM total | Conventional aggregate QEMU PSS | Clone aggregate QEMU PSS | Baseline disk allocation | Clone overlay allocation |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 128 MiB | 256 MiB | 342,937 KiB | 139,733 KiB | 43,393,024 B | 69,083,136 B |
| 1,024 MiB | 2,048 MiB | 431,827 KiB | 130,839 KiB | 43,393,024 B | 68,493,312 B |

In these individual samples, clone process PSS was 59% lower at 128 MiB and
70% lower at 1,024 MiB. PSS excludes KVM and other kernel memory. The 1 GiB
guest result does not mean two logical 1 GiB VMs use only 128 MiB of host
memory: the template RAM file had 177,410,048 bytes resident at the measured
point, and kernel memory was not included. Overlay allocation exceeded the
ordinary baseline disks in both samples, so this workload showed no disk
space saving.

## Limits

PSS excludes KVM and other kernel memory. The 1 GiB guest result does not mean
two logical 1 GiB VMs use only 128 MiB of host memory: the template RAM file
had 177,410,048 bytes resident at the measured point, and kernel memory was not
included. `smaps` totals do not identify individual guest-physical pages.
Overlay allocation exceeded the ordinary baseline disks in both samples, so
this workload showed no disk space saving. RAM and disk mutations remained
isolated.

A one-VM 64 MiB baseline attempt timed out before `READY`; therefore the
supported CLI minimum is not a guarantee that every guest boots at that size.
The 128 MiB sample is the lowest successful setting measured here.

Raw machine-readable outputs:

- [`baseline-128m.json`](baseline-128m.json)
- [`two-clone-identity-128m.json`](two-clone-identity-128m.json)
- [`two-clone-identity-1024m.json`](two-clone-identity-1024m.json)
