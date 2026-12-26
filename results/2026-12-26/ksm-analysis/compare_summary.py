#!/usr/bin/env python3
"""Compare analysis.json with each cell's summary.json; exit 1 on any mismatch."""

import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent


def main():
    cells = json.loads((HERE / "analysis.json").read_text())["cells"]
    compared, mismatches = 0, []
    for cell, analysis in cells.items():
        summary = json.loads((HERE.parent / cell / "summary.json").read_text())
        pairs = [("arm_order_counts", analysis["arm_order_counts"], summary["arm_order_counts"])]
        for field, ours in analysis["statistics"].items():
            if field.startswith("extra_"):
                continue
            theirs = summary["statistics"][field]
            pairs += [(f"{field}.{key}", ours[key], theirs[key])
                      for key in ("median", "min", "max", "per_trial")]
            pairs.append((f"{field}.n", ours["n"], theirs["known_count"]))
        compared += len(pairs)
        mismatches += [{"cell": cell, "value": name, "recomputed": a, "summary": b}
                       for name, a, b in pairs if a != b]
    report = {"values_compared": compared, "mismatch_count": len(mismatches), "mismatches": mismatches}
    (HERE / "summary-comparison.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report))
    return 1 if mismatches else 0


if __name__ == "__main__":
    sys.exit(main())
