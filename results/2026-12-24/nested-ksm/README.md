# Nested KVM KSM pilot (2026-12-24)

## Result

The paired DenseVM memory experiment completed inside a disposable Alpine Linux VM running under host KVM. It used two inner 256 MiB guests per arm and the synthetic initramfs from DenseVM's probe. The inner QEMU was Alpine's QEMU 11.0.5; the outer host QEMU was 11.1.4. This is explicitly a **nested-KVM pilot**, not evidence that native-host KSM milestones are complete.

The ordinary template-COW arm and the template-COW-plus-KSM arm both completed (`run-status.json`). The guest kernel started and ended with KSM `run=0`; the runner enabled it only for the KSM arm, then restored it. The host kernel KSM switch was `0` before and after, and the pilot did not write host KSM sysfs. The outer VM powered off and host QEMU exited with code 0.

| Measurement | Template COW | Template COW + KSM |
| --- | ---: | ---: |
| Clone PSS before/after (KiB, combined) | 116,383 / 116,451 | 111,944 / 112,028 |
| Guest KSM `pages_shared` delta | 0 | 334 |
| Guest KSM `pages_sharing` delta | 0 | 53 |
| Guest KSM `pages_unshared` delta | 0 | 45 |
| Guest KSM `pages_volatile` delta | 0 | 321 |
| ksmd CPU ticks delta | 0 | 5 |

The KSM arm completed 109 full scans in its comparison interval (the enclosing guest context read 110 by its later sample). The KSM counters are kernel-wide within the disposable outer guest, and the two arms ran sequentially. PSS moved slightly during both arms; these results do not establish a reliable PSS saving from KSM. `pages_sharing=53` corresponds to roughly 212 KiB of sharing at 4 KiB/page, subject to the host-global counter scope. Raw numbers are retained in `paired-artifacts/paired/comparison.json` and each arm's `result.json`.

The probe recorded successful template migration, unchanged template RAM, unique MAC and guest-generated identity responses, independent disk overlays, A-kill survival, and B survival while A rebooted. These are synthetic guest checks, not a full Linux service workload. Each overlay began at 200,704 allocated bytes and grew to 67,379,200 bytes after the probe's full-disk write. See both raw arm results for details.

## Method

1. Prepared the repo-pinned Alpine 3.24.2 x86_64 mini-rootfs and booted it as a 3,072 MiB, 2-vCPU outer QEMU/KVM VM on kernel `6.18.68-1-lts`.
2. Injected matching guest `kvm`/`kvm_intel` modules and ran `modprobe kvm_intel` during automated sysinit. `/dev/kvm` appeared. A paused inner `q35` QMP probe reported `query-kvm: enabled=true, present=true`.
3. Alpine's QEMU 11.0.5 lists `pc-q35-11.0` (the `q35` alias). The repository binary pins `pc-q35-11.1`, so a temporary build copy changed only that machine string to `pc-q35-11.0`. The exact source diff is `pilot-machine-pin.diff`; the static binary SHA-256 is `925ee9242f81acc464bb4dcd7bb70cf05b5113d1c8ddf61a00b2e0289a8e83ce`. No repository source was changed for this compatibility adjustment.
4. Installed Alpine `util-linux` 2.42.3-r1 in the disposable root because the probe requires `fincore` to measure RAM-file residency.
5. Ran `experiments/ksm/run.sh --out ... --count 2 --divergence-percent 0` as root in the outer guest. The runner measured matched COW and COW+KSM arms and restored the guest KSM run switch. A serial-file init script exported raw JSON and logs before clean shutdown.

## Scope and limits

- All KSM controls and counters in the paired result are from the **inner Alpine guest kernel**. They do not describe native host ksmd activity or physical sharing between outer host processes.
- The host KSM switch stayed disabled. No host KSM merge experiment or native PSS comparison was performed.
- This run required a disposable QEMU 11.0.5-specific pilot build. The normal repository build still pins QEMU 11.1's `pc-q35-11.1`; the pilot does not validate the normal host build against QEMU 11.0.5.
- Two 256 MiB synthetic guests, no real distribution services, and one 0%-divergence paired probe do not establish scaling, realistic workload savings, security under arbitrary guest attacks, or milestone completion.
- KSM counter deltas are guest-kernel-global. The PSS values are sequential measurements and vary between arms; they are not a controlled estimate of savings attributable solely to KSM.

## Evidence files

- `host-run.json`: host QEMU command/version, 3 GiB cap, exit status, and host KSM before/after.
- `paired-serial.log`: guest kernel/QEMU versions, module and `/dev/kvm` checks, `q35` machine list, paused QMP results, paired runner exit, guest KSM before/after, and poweroff marker.
- `paired-artifacts/paired/comparison.json`: paired summary and raw comparison counters/PSS.
- `paired-artifacts/paired/run-status.json`: arm completion and KSM restoration status.
- `paired-artifacts/paired/template-cow/result.json` and `template-cow-plus-ksm/result.json`: raw measurements and checks.
- `paired-artifacts/context.json`: guest KSM before/after and inner version/build identity.
- `qemu-11.0-check-paired-serial.log`: first QEMU 11.0.5 run showing the pinned `pc-q35-11.1` mismatch.
- `missing-fincore-paired-serial.log`: first compatible pilot run showing the missing utility blocker before `util-linux` was installed.
- `blocker.json`: original serial-control failure and earlier successful nested-KVM smoke.
