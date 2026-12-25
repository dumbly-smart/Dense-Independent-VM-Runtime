# Repeated paired native KSM experiment

Status: **incomplete**; completed 5 of 6 requested pairs.

Host KSM run value: 0 before, 0 after; restoration verified: True.

Arm order mode: `alternating-control-first-then-ksm-first`. Each trial's first arm is recorded in `summary.json`; alternating mode starts odd trials with control and even trials with KSM. See `summary.json` for per-trial values and medians/ranges. Each trial also keeps a streamed `runner.log` and any completed arm result JSON, including when its pair fails. Temporary RAM and disk artifacts are removed after each pair. KSM counters and ksmd CPU ticks are host-global, so unrelated host activity can affect them. A median is descriptive, not proof of causation.
