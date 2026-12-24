# Repeated RTC pause diagnostics

Nine corrected trials completed on one host with QEMU 11.1.4, Linux 6.18.68-1-lts, two one-vCPU synthetic guests, a seven-second QMP pause, and twelve seconds of post-resume sampling per trial.

| Clock mode | Paused A result | Running B result | PONG while A paused | Pause duration |
| --- | --- | --- | ---: | ---: |
| host | Passed alarm deadline without observed delivery (3/3) | Delivered (3/3) | 3/3 | 7,008–7,010 ms |
| rt | Passed alarm deadline without observed delivery (3/3) | Delivered (3/3) | 3/3 | 7,009–7,014 ms |
| vm | Delivered after resume (3/3) | Delivered (3/3) | 3/3 | 7,009–7,012 ms |

All trials passed RAM and disk isolation checks and reported an unchanged template. Per-trial JSON and checksums are retained here. The results establish this behavior only for the tested synthetic guest and QEMU/kernel; they do not identify the exact host/rt delivery loss point or generalize to other devices, guests, QEMU versions, or pause mechanisms.
