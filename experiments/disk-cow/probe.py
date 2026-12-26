#!/usr/bin/env python3
"""Measure qcow2 backing-overlay allocation under controlled disk writes."""

from __future__ import annotations

import argparse
import hashlib
import json
import shutil
import subprocess
from pathlib import Path
from typing import Any

DEFAULT_POINTS = (0, 1, 5, 10, 25, 50, 100)
SECTOR_SIZE = 4096
CLUSTER_SIZE = 65536


def written_bytes(size_mib: int, percentage: int) -> int:
    total_pages = size_mib * 1024 * 1024 // SECTOR_SIZE
    return (total_pages * percentage // 100) * SECTOR_SIZE


def sparse_cluster_indexes(size_mib: int, percentage: int) -> tuple[int, ...]:
    total_clusters = size_mib * 1024 * 1024 // CLUSTER_SIZE
    touched_clusters = total_clusters * percentage // 100
    if touched_clusters == 0:
        return ()
    return tuple(index * total_clusters // touched_clusters for index in range(touched_clusters))


def _run(command: list[str]) -> str:
    completed = subprocess.run(command, capture_output=True, text=True, check=False)
    if completed.returncode:
        raise RuntimeError(
            f"command failed ({completed.returncode}): {' '.join(command)}\n"
            f"stdout:\n{completed.stdout}\nstderr:\n{completed.stderr}"
        )
    return completed.stdout


def _info(qemu_img: str, path: Path) -> dict[str, Any]:
    data = json.loads(_run([qemu_img, "info", "--output=json", str(path)]))
    actual = data.get("actual-size")
    virtual = data.get("virtual-size")
    if type(actual) is not int or actual < 0 or type(virtual) is not int or virtual < 1:
        raise ValueError(f"qemu-img returned invalid size information for {path}")
    return data


def _allocated_bytes(path: Path) -> int:
    return path.stat().st_blocks * 512


def _io(qemu_io: str, image: Path, operation: str) -> str:
    return _run([qemu_io, "-f", "qcow2", "-c", operation, str(image)])


def _io_many(qemu_io: str, image: Path, operations: list[str]) -> str:
    command = [qemu_io, "-f", "qcow2"]
    for operation in operations:
        command.extend(("-c", operation))
    command.append(str(image))
    return _run(command)


def _verify_read(qemu_io: str, image: Path, pattern: str, offset: int, length: int) -> None:
    if length:
        _io(qemu_io, image, f"read -P {pattern} {offset} {length}")


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def run_probe(
    output: Path,
    *,
    size_mib: int = 64,
    points: tuple[int, ...] = DEFAULT_POINTS,
    layout: str = "contiguous",
    qemu_img: str = "qemu-img",
    qemu_io: str = "qemu-io",
) -> dict[str, Any]:
    if size_mib < 1:
        raise ValueError("disk size must be positive")
    if layout not in ("contiguous", "sparse-clusters"):
        raise ValueError("layout must be contiguous or sparse-clusters")
    if not points or any(type(value) is not int or not 0 <= value <= 100 for value in points):
        raise ValueError("write percentages must be from 0 through 100")
    if tuple(sorted(set(points))) != points:
        raise ValueError("write percentages must be unique and ascending")
    if shutil.which(qemu_img) is None or shutil.which(qemu_io) is None:
        raise ValueError("qemu-img and qemu-io must be available")
    output = output.resolve()
    if output.exists():
        raise ValueError(f"output path already exists: {output}")
    output.mkdir(mode=0o700, parents=True)
    base = output / "base.qcow2"
    _run(
        [
            qemu_img,
            "create",
            "-f",
            "qcow2",
            "-o",
            f"cluster_size={CLUSTER_SIZE}",
            str(base),
            f"{size_mib}M",
        ]
    )
    _io(qemu_io, base, f"write -P 0x5a 0 {size_mib}M")
    _verify_read(qemu_io, base, "0x5a", 0, size_mib * 1024 * 1024)
    base_hash_before = sha256(base)
    base_initial = _info(qemu_img, base)
    results = []

    for percentage in points:
        a = output / f"clone-a-{percentage:03d}.qcow2"
        b = output / f"clone-b-{percentage:03d}.qcow2"
        for clone in (a, b):
            _run(
                [
                    qemu_img,
                    "create",
                    "-f",
                    "qcow2",
                    "-o",
                    f"cluster_size={CLUSTER_SIZE}",
                    "-F",
                    "qcow2",
                    "-b",
                    str(base),
                    str(clone),
                    f"{size_mib}M",
                ]
            )
        cluster_indexes = sparse_cluster_indexes(size_mib, percentage)
        if layout == "contiguous":
            bytes_to_write = written_bytes(size_mib, percentage)
            write_operations = (
                [f"write -P 0xa5 0 {bytes_to_write}"] if bytes_to_write else []
            )
        else:
            bytes_to_write = len(cluster_indexes) * SECTOR_SIZE
            write_operations = [
                f"write -P 0xa5 {index * CLUSTER_SIZE} {SECTOR_SIZE}"
                for index in cluster_indexes
            ]
        base_content = "0x5a"
        _verify_read(qemu_io, a, base_content, 0, size_mib * 1024 * 1024)
        _verify_read(qemu_io, b, base_content, 0, size_mib * 1024 * 1024)
        if write_operations:
            _io_many(qemu_io, a, write_operations)
        if layout == "contiguous":
            _verify_read(qemu_io, a, "0xa5", 0, bytes_to_write)
            _verify_read(
                qemu_io,
                a,
                base_content,
                bytes_to_write,
                size_mib * 1024 * 1024 - bytes_to_write,
            )
        else:
            verification = []
            for index in cluster_indexes:
                offset = index * CLUSTER_SIZE
                verification.append(f"read -P 0xa5 {offset} {SECTOR_SIZE}")
                verification.append(
                    f"read -P {base_content} {offset + SECTOR_SIZE} "
                    f"{CLUSTER_SIZE - SECTOR_SIZE}"
                )
            if verification:
                _io_many(qemu_io, a, verification)
        _verify_read(qemu_io, b, base_content, 0, size_mib * 1024 * 1024)
        a_info = _info(qemu_img, a)
        b_info = _info(qemu_img, b)
        for image, image_info in ((a, a_info), (b, b_info)):
            backing = Path(image_info.get("full-backing-filename", image_info.get("backing-filename", "")))
            if backing.resolve() != base:
                raise RuntimeError(f"{image} does not point to the intended base: {backing}")
        results.append(
            {
                "requested_write_percent": percentage,
                "write_layout": layout,
                "percentage_basis": "logical disk bytes" if layout == "contiguous" else "clusters touched",
                "effective_write_bytes": bytes_to_write,
                "clusters_touched": (
                    len(cluster_indexes)
                    if layout == "sparse-clusters"
                    else (bytes_to_write + CLUSTER_SIZE - 1) // CLUSTER_SIZE
                ),
                "overlay_a_actual_size_bytes": a_info["actual-size"],
                "overlay_a_allocated_bytes": _allocated_bytes(a),
                "overlay_b_actual_size_bytes": b_info["actual-size"],
                "overlay_b_allocated_bytes": _allocated_bytes(b),
                "backing_chain_valid": True,
                "a_write_is_private": True,
                "b_retains_base_contents": True,
            }
        )

    base_hash_after = sha256(base)
    if base_hash_before != base_hash_after:
        raise RuntimeError("base image changed during overlay writes")
    return {
        "experiment": "qcow2-disk-cow-allocation",
        "qemu_img_version": _run([qemu_img, "--version"]).strip(),
        "qemu_io_version": _run([qemu_io, "--version"]).strip(),
        "disk_size_mib": size_mib,
        "sector_size_bytes": SECTOR_SIZE,
        "cluster_size_bytes": CLUSTER_SIZE,
        "write_layout": layout,
        "base": {
            "path": base.name,
            "actual_size_bytes": base_initial["actual-size"],
            "allocated_bytes": _allocated_bytes(base),
            "sha256_before": base_hash_before,
            "sha256_after": base_hash_after,
            "unchanged": True,
        },
        "points": results,
        "scope": "qcow2 block-layer experiment using qemu-io, not an independently running guest VM",
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="new output directory")
    parser.add_argument("--size-mib", type=int, default=64)
    parser.add_argument("--percentages", type=int, nargs="+", default=DEFAULT_POINTS)
    parser.add_argument(
        "--layout",
        choices=("contiguous", "sparse-clusters"),
        default="contiguous",
        help="write a contiguous prefix or one sector in the selected qcow2 clusters",
    )
    parser.add_argument("--qemu-img", default="qemu-img")
    parser.add_argument("--qemu-io", default="qemu-io")
    args = parser.parse_args()
    try:
        result = run_probe(
            args.out,
            size_mib=args.size_mib,
            points=tuple(args.percentages),
            layout=args.layout,
            qemu_img=args.qemu_img,
            qemu_io=args.qemu_io,
        )
    except (OSError, ValueError, RuntimeError, json.JSONDecodeError) as error:
        parser.error(str(error))
    output = args.out.resolve()
    (output / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    print(output / "result.json")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
