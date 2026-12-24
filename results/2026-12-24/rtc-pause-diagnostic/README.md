# QMP pause and RTC alarm diagnostic

The opt-in diagnostic arms an RTC alarm in two one-vCPU guests. It QMP-pauses clone A for seven host-monotonic seconds while clone B stays running, checks B with a serial ping, then samples both guests for twelve seconds after A resumes. It records QMP state/timestamps, alarm event count/flags, guest epoch, RTC time, alarm time, enable/pending fields, and the generic RTC interrupt counter. Generic RTC interrupt-counter growth alone never proves alarm delivery.

## Results

Corrected sampler trials completed in `host` and `rt` modes with two 256 MiB clones each. QEMU was 11.1.4 on host kernel 6.18.68-1-lts. In both, QMP confirmed A paused for about seven host seconds, B stayed running and returned `PONG` during A's pause. B observed one RTC alarm event with RTC_AF set. A's guest epoch and RTC time passed its programmed deadline after resume, while the alarm worker remained armed and `/proc/driver/rtc` reported enabled and not pending. A is classified `passed_without_observed_delivery`; B is `delivered`. A's alarm event and flag fields are unknown and remain JSON null.

A corrected `vm`-clock trial was subsequently completed with the same guest and sampler. Clone A remained armed on its first post-resume sample, then observed one worker event with flags 160 (`RTC_IRQF | RTC_AF`); clone B delivered as the running control and answered `PONG` while A was paused. Stop/resume timestamps indicate an approximately seven-second pause. See [`corrected vm trial`](vm-corrected/README.md). The older vm-clock run remains preserved as historical evidence and is kept separate from the corrected result.

Host KSM stayed `run=0` throughout. No QEMU process remained after the run. `comparison.json` summarizes all corrected modes and separately records the older prior-run vm evidence. Successful runs used short `/tmp` output paths. Transient probe directories with RAM backing files were not exported; compact result JSON, status, and checksums were retained.

The diagnostic reports guest-visible alarm delivery state and RTC clock progression. It does not establish exact hardware interrupt timing.
A first host invocation was rejected before QEMU launch because the long repository output path made the QMP socket 108 bytes, one byte above its 107-byte limit; preserved in `host/console-first-attempt.log`. Another corrected host invocation was blocked by the memory guard and is retained. Successful runs used short `/tmp` output paths. Transient probe directories with RAM backing files were not exported; result JSON, logs, status, and provenance were retained.

The diagnostic reports guest-visible alarm delivery state and RTC clock progression. It does not establish exact hardware interrupt timing.
