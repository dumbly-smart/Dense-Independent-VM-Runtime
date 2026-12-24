# Repeated paired native KSM experiment

Status: **complete**; completed 5 of 5 requested pairs.

Host KSM run value: 0 before, 0 after; restoration verified: True.

Each trial runs a KSM-off control followed by the KSM-enabled arm. See `summary.json` for per-trial values and medians/ranges. The paired after-run QEMU process PSS reduction (control minus KSM arm) had a median of 5,605 KiB and ranged from 4,922 to 5,886 KiB. The paired RAM-mapping PSS reduction had a median of 1,157 KiB and ranged from 739 to 1,273 KiB. The probe retains only machine-readable JSON in this directory; temporary RAM and disk artifacts are removed after each pair. KSM counters and ksmd CPU ticks are host-global, so unrelated host activity can affect them. These are five sequential pairs of one host/configuration with no randomization; the measured PSS difference is descriptive evidence, not proof that KSM caused all of the difference or that a larger fleet would save the same amount.
