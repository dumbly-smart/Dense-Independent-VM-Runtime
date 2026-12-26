# Debian 13 guest probe, run 1

Date: 2026-12-27 (probe started 2026-12-26T20:30:44Z by the host clock).

## Command

Preparation, run from the repository root at commit d7cdbf9 (code unchanged):

    sh examples/alpine/prepare.sh ALPINE_ROOTFS_TAR c5ca053cfe1d85c5b96dff8b9bc57045f7f184a30ffb6b65776409ca90388677 $HOME/dv-scratch/alpine
    DENSEVM_ALPINE_GUEST=$HOME/dv-scratch/alpine sh examples/debian/prepare.sh /home/xtrmn8/dvm-resources/debian-13-genericcloud-amd64-20261217-2695.tar.xz fa99a94c20404b39599616709aecb30b5fdc44097d140d81f1d69073b9d17dbf5ecc7118fbf546c5e9237e5f0a1626cd96ef8a4efbb07757393e8b35d0f6197e $HOME/dv-scratch/debian

Probe:

    target/debug/densevm probe --guest $HOME/dv-scratch/debian --count 2 --ram-mib 256 --vcpus 1 --skip-guest-oom --out $HOME/dv-scratch/deb-run-1

Exit codes: Alpine prepare 0, Debian prepare 0, probe 0.
The Alpine minirootfs was verified against its SHA-256 before use. The Debian archive matched the pinned SHA-512 and size.

## Host

- `uname -r`: 6.18.68-1-lts
- `qemu-system-x86_64 --version`: QEMU emulator version 11.1.4
- KSM (`/sys/kernel/mm/ksm/run`): 0 before and after the run.
- No qemu-system process remained after the run.

## Result as reported by the probe (result.json)

Per-check values are copied from the probe output.

- Ready: baseline count-ready reached in 12304 ms (`time_to_count_ready_ms`). The serial login prompt was reported, and the distribution checkpoint reported `systemd=true journald=true networkd=true getty=true`.
- Process isolation: `process_isolation_status` = verified; pair verified = true.
- Disk, RAM, and extra-clone isolation: all true. Surviving clones verified: true.
- Survival: b survives a kill = true; b survives guest reboot = true; a guest reboot observed = true.
- Backing and template: backing verified = true; template RAM unchanged = true; divergence_all verified = true.
- Identity: identity_unique = true; mac_unique = true; vmgenid_unique = true; SSH host keys present and unique = true; vmgenid reaction VERIFIED in both clones (event_delta=1); `identity_validation_verified` = true.
- DHCP: UNKNOWN. The probe states "the tested guest does not run a DHCP client; unique MAC and static IP values do not prove DHCP client identity". Method: not measured.
- Guest OOM: skipped (`--skip-guest-oom`).
- Guest crash: not run (requires at least three clones).
- Other checks not listed: nmi, maskable-interrupt, sibling-timer, vCPU register state, TSC_AUX, RTC alarm, and parking were not requested in this run.
- Error text: none in the probe's console output (`probe-stdout.log`).

Note on identity validation: the probe output reports `identity_validation_verified: true`, but its top-level `identity_validation` key is null. The guest metadata (`guest-metadata.json`) records `identity_validation: false` and `boot_tested: false`. These were left as produced. No metadata was edited to set identity_validation to true.

## Limits

- One host, one Debian 13 image (20261217-2695), one run.
- 256 MiB RAM, one vCPU, two clones.
- The DHCP client identity is UNKNOWN in this run, so the dhcpcd fallback is not validated here.
- Guest OOM and crash-isolation checks were not exercised.
- Processes on one host simulate isolation boundaries; this is not a TEE and not a claim of hardware isolation.
- The probe writes no metadata.json of its own. `guest-metadata.json` is the Debian guest metadata written by the prepare script.

## Files

- `result.json`: probe result as written by the probe.
- `probe-stdout.log`: probe console output.
- `guest-metadata.json`: Debian guest metadata from examples/debian/prepare.sh.
- `template.qemu.log`, `clone-000.qemu.log`, `clone-001.qemu.log`: QEMU stderr for the template and clones.
- `SHA256SUMS`: hashes of every other file in this directory.
