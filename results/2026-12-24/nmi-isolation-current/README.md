# Current-build NMI isolation

A QMP `inject-nmi` directed to clone A incremented A's guest NMI counter from 0 to 1; clone B stayed at 0. The current-build ignored KVM integration passed on QEMU 11.1.4 / Linux 6.18.68-1-lts. This establishes target-process NMI delivery for this probe only; it does not test queued maskable interrupts or exact delivery timing.
