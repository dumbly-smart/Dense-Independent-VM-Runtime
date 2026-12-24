# Corrected vm-clock RTC pause trial

The corrected diagnostic ran two one-vCPU clones with QEMU RTC `clock=vm`.
Clone A's five-second RTC alarm was armed, A was QMP-paused for seven host
seconds, and B remained a running control. A's first post-resume sample still
showed the alarm armed before its deadline; later samples observed one worker
event with flags 160 (`RTC_IRQF | RTC_AF`). The paused clone and running
control both classified `delivered`. B answered `PONG` during A's pause.

QMP stop/resume confirmation timestamps were 12/15 ms for request/paused and
7,029 ms for resumed, giving an approximately seven-second pause. Both clones
retained RAM/disk isolation, and the template remained unchanged. This is one
corrected run on one host/QEMU/kernel/synthetic guest; it supports the prior
vm-clock observation but is not a general timer-semantics proof.
