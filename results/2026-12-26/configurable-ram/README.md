# Configurable guest RAM and Alpine identity proof

## Method

Both `densevm probe` and `densevm benchmark baseline` now accept `--ram-mib`.
The accepted values are 64 through 8192 MiB in 64 MiB steps; the default stays
256 MiB. The probe keeps its 2 GiB available-memory floor and scales its
calculated budget with configured RAM. This run used 128 MiB for every VM.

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
```

The one-VM baseline command verified that QEMU received `-m 128M` and reached
`READY` in 2,410 ms. The two-clone run verified both clone identities and
DHCP client identifiers, SSH host-key rotation, VMGenID-triggered kernel RNG
reseed events, RAM and disk isolation, backing integrity, unchanged template
RAM, and clone B's continued operation after clone A was killed. The separate
guest OOM workload was skipped.

The clone result records `-m 128M` on the baseline and clone QEMU processes,
and `size=128M` on the template's shared RAM backend. Fixture provenance is
saved in [`alpine-fixture-metadata.json`](alpine-fixture-metadata.json). Inputs
were pinned as follows:

| Input | SHA-256 |
| --- | --- |
| Alpine 3.24.2 minirootfs archive | `c5ca053cfe1d85c5b96dff8b9bc57045f7f184a30ffb6b65776409ca90388677` |
| `apk-tools-static` 3.0.15-r0 | `faa51811a01dac892d233192b8e11c56795f93aa97ddf1f7642e93146e358e99` |
| Built guest kernel | `e1d8a4077ebd6920733e9e92110addf5cd2f37f383fc38295bff94f311b426e2` |
| Built guest disk | `6e515102ee8b990a7f5d9d19709f4b2924a893873e9a08609497191d048d930e` |

## Measurements and limits

The two conventional baseline VMs had aggregate QEMU-process PSS of 342,937
KiB at readiness. The two clones had aggregate QEMU-process PSS of 139,733 KiB
before deliberate divergence. That is a 59% lower process-PSS reading in this
single run. It excludes KVM and other kernel memory and is not a whole-host
memory-savings claim. The clones each reported about 31.2 MiB of shared dirty
template mapping; `smaps` totals do not identify individual guest-physical
pages.

The two qcow2 clone overlays allocated 69,083,136 bytes in total, versus
43,393,024 bytes for the measured conventional baseline disks. This prepared
identity guest wrote more overlay data in this sample, so this result does not
show a storage saving. RAM and disk mutations remained isolated.

A one-VM 64 MiB baseline attempt timed out before `READY`; therefore the
supported CLI minimum is not a guarantee that every guest boots at that size.
The 128 MiB sample is the lowest successful setting measured here.

Raw machine-readable outputs:

- [`baseline-128m.json`](baseline-128m.json)
- [`two-clone-identity-128m.json`](two-clone-identity-128m.json)
