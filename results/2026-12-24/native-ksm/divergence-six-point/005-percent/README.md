# Repeated paired native KSM experiment

Status: **complete**; completed 3 of 3 requested pairs.

Host KSM run value: 0 before, 0 after; restoration verified: True.

Each trial runs a KSM-off control followed by the KSM-enabled arm. See `summary.json` for per-trial values and medians/ranges. The probe retains only machine-readable JSON in this directory; temporary RAM and disk artifacts are removed after each pair. KSM counters and ksmd CPU ticks are host-global, so unrelated host activity can affect them. A median is descriptive, not proof of causation.
