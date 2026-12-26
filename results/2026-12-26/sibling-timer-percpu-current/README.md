# Per-vCPU local timer counter during sibling pause

This current-build run used QEMU 11.1.4, Linux 6.18.68-1-lts, and two one-vCPU
synthetic guests. The probe paused each clone in turn for about 1.2 seconds and
sampled the other clone while it remained running. It recorded both the
guest's 10 ms timerfd and the per-CPU `LOC` counters from guest
`/proc/interrupts` before and after the pause interval.

| Paused clone | Running sibling | Timerfd expirations | Guest `LOC` delta | Per-vCPU `LOC` delta |
| --- | --- | ---: | ---: | ---: |
| A | B | 120–121 | 261–266 | CPU 0: 261–266 |
| B | A | 120–121 | 259–265 | CPU 0: 259–265 |

All six trials passed: the target clone remained QMP-paused, the sibling stayed
QMP-running and answered `PONG`, timerfd expirations advanced, and the
sibling's CPU 0 `LOC` counter increased. The probe now returns `LOC` values by
guest CPU alongside the historical aggregate. This is a guest-visible Linux
local-timer interrupt counter. It does not expose the exact QEMU/KVM APIC
delivery timestamp, pending IRR/ISR state, or interrupts inside the paused
clone during the pause; those remain separate questions.

Raw output: [`result.json`](result.json). Reproduce on a host with working
QEMU/KVM and enough memory headroom, using an existing scratch filesystem:

```sh
TMPDIR=/path/to/existing-scratch-directory \
  cargo test --test probe \
  running_sibling_timerfd_continues_when_other_vm_is_paused \
  -- --ignored --nocapture
```
