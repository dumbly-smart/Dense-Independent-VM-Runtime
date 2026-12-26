# RTC alarm behavior across QMP stop/resume

## Question

When a guest's emulated RTC alarm expires while QEMU is stopped with QMP,
does the guest receive the alarm after QEMU resumes? Does QEMU's selected RTC
clock change that outcome?

This probes one timing-related guest-visible behavior. It does not establish
general timer fidelity, nor does it isolate a lost event to QEMU timer
processing, interrupt injection, or the guest RTC handler.

## Mechanism

The opt-in command is:

```sh
densevm probe --out /path/to/run --skip-guest-oom --rtc-alarm --rtc-clock host
```

`--rtc-clock` accepts QEMU's `host`, `rt`, and `vm` values and is only valid
with `--rtc-alarm`. If omitted, QEMU's default is preserved. When set, the
selected `-rtc clock=...` argument is applied to the conventional baseline,
template, and every restored clone. The result records the requested clock and
the actual QEMU argument vectors.

The guest arms an alarm five seconds in the future while running, waits for
the event, then arms another alarm and is stopped via QMP for seven seconds.
After resuming, the guest waits up to 22 seconds. Both clones are tested in
each phase. The alarm event requires `RTC_AF` in the guest RTC event flags.

QEMU's manual says the RTC defaults to host system time, `rt` uses a host
monotonic clock where available, and `vm` uses virtual time that does not
advance during suspension. See the official [QEMU 11.1.2 `-rtc` documentation](https://qemu.readthedocs.io/en/v11.1.2/system/invocation.html#rtc-clock).

## Result

Two sequential runs per mode were collected on QEMU 11.1.2 / Linux
7.2.11-arch1-1. In all six runs, each running control alarm fired once in
both clones with flags 160 (`RTC_IRQF | RTC_AF`).

| QEMU RTC clock | Running controls | Alarms after 7-second QMP stop | Result |
| --- | --- | --- | --- |
| `host` | A and B delivered | A and B missed | RTC was past the programmed alarm; `alarm_IRQ: yes`, `alrm_pending: no` |
| `rt` | A and B delivered | A and B missed | RTC was past the programmed alarm; `alarm_IRQ: yes`, `alrm_pending: no` |
| `vm` | A and B delivered | A and B delivered | One event per clone with `RTC_AF` |

Both virtual-clock runs delivered after resume. The four host and monotonic
clock paused trials missed. The virtual-clock result is consistent with
pausing RTC progress during QMP stop: the alarm remains ahead of guest RTC
time and fires after resume. This pattern repeated on one machine, but does
not establish behavior across QEMU versions, guests, or other pause types.
The exact loss point for host and monotonic trials remains unknown.

## Follow-up state sampling (2026-12-24)

The follow-up diagnostic used two one-vCPU clones, armed an alarm five guest
seconds ahead, paused clone A for seven host seconds, kept B running as a
control, and sampled both guests for twelve seconds after resuming A. B
answered `PONG` while A was paused. The corrected `host` and `rt` trials both
showed A's guest epoch passing its recorded deadline while the worker remained
armed and `/proc/driver/rtc` reported the alarm enabled but not pending. The
alarm event and `RTC_AF` fields remained unknown, so A is classified
`passed_without_observed_delivery`. B observed an alarm event with `RTC_AF` and
is classified `delivered`.

The corrected `vm` diagnostic was subsequently run on 2026-12-24. It used two
one-vCPU clones, paused A for approximately seven seconds, and sampled both
guests for twelve seconds after resume. A remained armed before the alarm
deadline on its first post-resume sample, then recorded one worker event with
flags 160 (`RTC_IRQF | RTC_AF`). B delivered as the running control and
answered PONG while A was paused. The raw evidence is in
[`corrected vm trial`](../results/2026-12-24/rtc-pause-diagnostic/vm-corrected/README.md).
This is one corrected trial and supports, but does not generalize, the earlier
vm-clock observation.

The diagnostic was then repeated three times per clock mode on the same host,
QEMU, kernel, and synthetic guest. In all three `host` and all three `rt` runs,
A's guest RTC passed its deadline but A remained armed with no pending alarm;
all six running controls delivered and answered PONG during A's pause. In all
three `vm` runs, paused A delivered after resume and B delivered as control.
The measured pause windows ranged from 7,008 to 7,014 ms. The full per-trial
records are in [`repeated RTC trials`](../results/2026-12-24/rtc-pause-diagnostic/repeated-3/README.md).
These repetitions improve confidence for this particular configuration but
do not cover other guest distributions, QEMU versions, or pause mechanisms.

The new observations distinguish a missed guest-visible alarm from an alarm
whose guest deadline has not yet passed for these specific runs. They still
do not locate the failure within QEMU device state, interrupt injection, or
guest handling. The generic RTC interrupt counter can also advance for
periodic interrupts, so its increase alone does not prove alarm delivery. See
the [raw comparison and attempt records](../results/2026-12-24/rtc-pause-diagnostic/README.md).

## Reproduction and raw data

Run each command separately, using a fresh short output path:

```sh
cargo run -- probe --out /tmp/rtc-host --skip-guest-oom --rtc-alarm --rtc-clock host --divergence-percent 0
cargo run -- probe --out /tmp/rtc-rt --skip-guest-oom --rtc-alarm --rtc-clock rt --divergence-percent 0
cargo run -- probe --out /tmp/rtc-vm --skip-guest-oom --rtc-alarm --rtc-clock vm --divergence-percent 0
```

The captured raw QEMU command for the template and both clones must contain
the requested `-rtc clock=...` value. Results from this host are in
[`rtc-clock-comparison.json`](../results/kvm-recovery-2026-10-30/rtc-clock-comparison.json),
with the first sample per mode and full repeat results beside it:
[`host`](../results/kvm-recovery-2026-10-30/rtc-clock-host.json),
[`rt`](../results/kvm-recovery-2026-10-30/rtc-clock-rt.json), and
[`vm`](../results/kvm-recovery-2026-10-30/rtc-clock-vm.json), plus
[`host repeat`](../results/kvm-recovery-2026-10-30/rtc-clock-host-repeat.json),
[`rt repeat`](../results/kvm-recovery-2026-10-30/rtc-clock-rt-repeat.json),
and [`vm repeat`](../results/kvm-recovery-2026-10-30/rtc-clock-vm-repeat.json).

The ignored live integration test
`probe_records_guest_rtc_alarm_delivery_with_virtual_clock` checks the
template/clone command configuration and alarm report on a host with working
QEMU/KVM.

## Current-build repeat (2026-12-26)

The diagnostic was repeated three times per clock mode on QEMU 11.1.4 and
Linux 6.18.68-1-lts. Each trial paused clone A for 7,011–7,017 ms while clone
B remained live. All six `host`/`rt` trials had the same specific outcome:
A's guest RTC passed the alarm deadline, the alarm worker remained armed, no
alarm was pending, and no alarm event/`RTC_AF` was observed after resume. The
three `vm` trials delivered after resume. B delivered its running control alarm
and answered PONG in all nine trials. RAM/disk isolation and template RAM
immutability checks passed in every run.

This is a fresh repeated sample on the current host/QEMU/kernel, not evidence
that the behavior is universal. It still does not identify whether the
host/rt event is lost in QEMU's RTC emulation, interrupt injection, or guest
event handling. The full summary, raw JSON, and reproduction command are in
the [`current-build results`](../results/2026-12-26/rtc-pause-current/README.md).
