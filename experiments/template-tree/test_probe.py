import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from probe import (
    _ensure_experiment_output,
    _quota_enabled_for_path,
    _run_in_directory,
    backing_chain,
    build_child_generation_manifest,
    extend_backing_chain,
    load_template_artifacts,
    main,
    make_overlay,
    parse_ram_mapping,
    publish_atomically,
    recover_staging,
    required_template_tree_disk_bytes,
    validate_generation_manifest,
)


class RamMappingTests(unittest.TestCase):
    def test_template_tree_quota_detection_uses_deepest_decoded_mount(self) -> None:
        mountinfo = (
            "1 0 8:1 / / rw,relatime - ext4 /dev/root rw,relatime\n"
            "2 1 8:1 /quota /tmp/dense\\040space rw,relatime,usrquota - ext4 /dev/root rw,relatime,usrquota\n"
            "3 2 8:2 / /tmp/dense\\040space/unlimited rw,relatime - ext4 /dev/data rw,relatime\n"
        )

        self.assertTrue(_quota_enabled_for_path(Path("/tmp/dense space/output"), mountinfo))
        self.assertFalse(_quota_enabled_for_path(Path("/tmp/dense space/unlimited/output"), mountinfo))

    def test_template_tree_disk_budget_covers_full_migration_and_child_ram(self) -> None:
        self.assertEqual(
            required_template_tree_disk_bytes(1024**3, 64 * 1024**2),
            3 * 1024**3 + 64 * 1024**2,
        )
        with self.assertRaisesRegex(ValueError, "RAM must be positive"):
            required_template_tree_disk_bytes(0, 1)

    def test_template_tree_disk_gate_refuses_before_qemu_or_output_creation(self) -> None:
        import tempfile
        from types import SimpleNamespace
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            artifacts = {name: root / name for name in ("memory.img", "base.qcow2", "machine-state")}
            for path in artifacts.values():
                path.write_bytes(b"artifact")
            output = root / "output"
            source = {
                "metadata": {},
                "ram": artifacts["memory.img"],
                "disk": artifacts["base.qcow2"],
                "machine_state": artifacts["machine-state"],
                "qemu_command": [],
                "template_qemu_command": [],
                "memory_size": "1G",
                "memory_size_bytes": 1024**3,
                "initial_ram": "RAM 0",
                "initial_disk": "DISK 0",
            }
            with (
                patch("probe.load_template_artifacts", return_value=source),
                patch(
                    "probe._read_mountinfo",
                    return_value="1 0 8:1 / / rw,relatime - ext4 /dev/root rw,relatime\n",
                ),
                patch("probe.shutil.disk_usage", return_value=SimpleNamespace(free=2_000_000_000)),
                patch("probe.launch") as launch,
                patch("probe._ensure_experiment_output") as create_output,
                self.assertRaisesRegex(ValueError, "two RAM-sized migration artifacts"),
            ):
                _run_in_directory(root, output)

            launch.assert_not_called()
            create_output.assert_not_called()
            self.assertFalse(output.exists())

    def test_template_tree_quota_gate_refuses_before_disk_check_or_output_creation(self) -> None:
        import tempfile
        from unittest.mock import patch

        mountinfo = (
            "1 0 8:1 / / rw,relatime - ext4 /dev/root rw,relatime\n"
            "2 1 0:32 / /tmp rw,nosuid,nodev,usrquota - tmpfs tmpfs rw,size=8G\n"
        )
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            artifacts = {name: root / name for name in ("memory.img", "base.qcow2", "machine-state")}
            for path in artifacts.values():
                path.write_bytes(b"artifact")
            output = root / "output"
            source = {
                "metadata": {},
                "ram": artifacts["memory.img"],
                "disk": artifacts["base.qcow2"],
                "machine_state": artifacts["machine-state"],
                "qemu_command": [],
                "template_qemu_command": [],
                "memory_size": "1G",
                "memory_size_bytes": 1024**3,
                "initial_ram": "RAM 0",
                "initial_disk": "DISK 0",
            }
            with (
                patch("probe.load_template_artifacts", return_value=source),
                patch("probe._read_mountinfo", return_value=mountinfo),
                patch("probe.shutil.disk_usage") as disk_usage,
                patch("probe.launch") as launch,
                patch("probe._ensure_experiment_output") as create_output,
                self.assertRaisesRegex(ValueError, "quota enforcement enabled"),
            ):
                _run_in_directory(root, output)

            disk_usage.assert_not_called()
            launch.assert_not_called()
            create_output.assert_not_called()
            self.assertFalse(output.exists())

    def test_sums_matching_ram_vmas_and_ignores_unrelated_mappings(self) -> None:
        sample = """\
00400000-00401000 r--p 00000000 08:01 1 /tmp/template-memory.img
Size: 4 kB
Rss: 4 kB
Pss: 3 kB
Shared_Clean: 0 kB
Shared_Dirty: 4 kB
Private_Clean: 0 kB
Private_Dirty: 0 kB
00500000-00501000 rw-p 00000000 00:00 0 [heap]
Size: 4 kB
Rss: 4 kB
Pss: 4 kB
Shared_Clean: 0 kB
Shared_Dirty: 0 kB
Private_Clean: 0 kB
Private_Dirty: 4 kB
00600000-00601000 rw-p 00001000 08:01 1 /tmp/template-memory.img
Size: 4 kB
Rss: 4 kB
Pss: 2 kB
Shared_Clean: 0 kB
Shared_Dirty: 0 kB
Private_Clean: 0 kB
Private_Dirty: 4 kB
"""
        self.assertEqual(
            parse_ram_mapping(sample, "/tmp/template-memory.img"),
            {
                "pss_kib": 5,
                "shared_clean_kib": 0,
                "shared_dirty_kib": 4,
                "private_clean_kib": 0,
                "private_dirty_kib": 4,
            },
        )

    def test_requires_a_matching_ram_mapping(self) -> None:
        with self.assertRaisesRegex(RuntimeError, "no smaps VMA"):
            parse_ram_mapping("00400000-00401000 rw-p 0 00:00 0 [heap]\n", "/tmp/missing.img")


class GenerationManifestTests(unittest.TestCase):
    def test_manifest_records_hashed_artifacts_and_parent_disk_provenance(self) -> None:
        import json
        import tempfile
        from hashlib import sha256

        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            output = root / "tree"
            source.mkdir()
            output.mkdir()
            files = {
                source / "result.json": b"source result",
                source / "memory.img": b"root ram",
                source / "machine-state": b"root state",
                source / "base.qcow2": b"root disk",
                output / "child-memory.img": b"child ram",
                output / "child-machine-state": b"child state",
                output / "parent.qcow2": b"parent disk",
            }
            for path, content in files.items():
                path.write_bytes(content)

            manifest = build_child_generation_manifest(
                source,
                output,
                memory_size_bytes=256 * 1024 * 1024,
                qemu_version="QEMU emulator version 11.1.2",
                qemu_command=["-machine", "q35", "-device", "virtio-net-pci"],
            )
            written = json.loads((output / "generation.json").read_text())

            self.assertEqual(manifest, written)
            self.assertEqual(manifest["schema_version"], 4)
            self.assertEqual(manifest["parent"]["template_dir"], "../source")
            child_artifacts = [
                sha256(b"child ram").hexdigest(),
                sha256(b"child state").hexdigest(),
                sha256(b"parent disk").hexdigest(),
            ]
            expected_generation_id = sha256(
                json.dumps(child_artifacts, separators=(",", ":")).encode()
            ).hexdigest()
            self.assertEqual(manifest["generation_id"], f"sha256:{expected_generation_id}")
            self.assertEqual(manifest["parent"]["artifacts"]["result"]["sha256"], sha256(b"source result").hexdigest())
            self.assertEqual(manifest["parent"]["artifacts"]["ram"]["sha256"], sha256(b"root ram").hexdigest())
            self.assertEqual(manifest["parent"]["artifacts"]["machine_state"]["sha256"], sha256(b"root state").hexdigest())
            self.assertEqual(manifest["ram"]["path"], "child-memory.img")
            self.assertEqual(manifest["ram"]["sha256"], sha256(b"child ram").hexdigest())
            self.assertEqual(manifest["ram"]["logical_size_bytes"], 256 * 1024 * 1024)
            self.assertEqual(manifest["machine_state"]["sha256"], sha256(b"child state").hexdigest())
            self.assertEqual(manifest["disk"]["backing_path"], "../source/base.qcow2")
            self.assertEqual(manifest["disk"]["sha256"], sha256(b"parent disk").hexdigest())
            self.assertEqual(manifest["qemu_command"], ["-machine", "q35", "-device", "virtio-net-pci"])
            validation = validate_generation_manifest(output / "generation.json")
            self.assertEqual(validation["status"], "verified")
            manifest["parent"]["template_dir"] = str(source.resolve())
            (output / "generation.json").write_text(json.dumps(manifest))
            with self.assertRaisesRegex(ValueError, "v4 parent path must be relative"):
                validate_generation_manifest(output / "generation.json")
            manifest["parent"]["template_dir"] = "../source"
            manifest["disk"]["backing_path"] = str((source / "base.qcow2").resolve())
            (output / "generation.json").write_text(json.dumps(manifest))
            with self.assertRaisesRegex(ValueError, "v4 disk backing path must be relative"):
                validate_generation_manifest(output / "generation.json")
            manifest["disk"]["backing_path"] = "../source/base.qcow2"
            (output / "generation.json").write_text(json.dumps(manifest))
            relocated = root / "relocated"
            import shutil
            shutil.copytree(root, relocated, ignore=shutil.ignore_patterns("relocated"))
            moved_validation = validate_generation_manifest(relocated / "tree/generation.json")
            self.assertEqual(moved_validation["status"], "verified")
            self.assertEqual(validation["generation_id"], manifest["generation_id"])
            self.assertEqual(validation["checked_artifacts"], 7)

            (output / "child-memory.img").write_bytes(b"modified ram")
            with self.assertRaisesRegex(RuntimeError, "hash mismatch"):
                validate_generation_manifest(output / "generation.json")

    def test_child_generation_manifest_tracks_parent_generation_artifact_names(self) -> None:
        import json
        import tempfile

        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "generation-a"
            output = root / "generation-b"
            source.mkdir()
            output.mkdir()
            (source / "result.json").write_text(json.dumps({"guest": {}}))
            (source / "generation.json").write_text(
                json.dumps(
                    {
                        "schema_version": 2,
                        "ram": {"path": "child-memory.img"},
                        "machine_state": {"path": "child-machine-state"},
                        "disk": {"path": "parent.qcow2"},
                    }
                )
            )
            for path, contents in (
                (source / "child-memory.img", b"generation A RAM"),
                (source / "child-machine-state", b"generation A state"),
                (source / "parent.qcow2", b"generation A disk"),
                (output / "child-memory.img", b"generation B RAM"),
                (output / "child-machine-state", b"generation B state"),
                (output / "parent.qcow2", b"generation B disk"),
            ):
                path.write_bytes(contents)

            manifest = build_child_generation_manifest(
                source,
                output,
                memory_size_bytes=256 * 1024 * 1024,
                qemu_version="QEMU emulator version 11.1.2",
                qemu_command=["-machine", "q35"],
            )

            self.assertEqual(manifest["schema_version"], 4)
            self.assertEqual(manifest["parent"]["artifacts"]["ram"]["path"], "child-memory.img")
            self.assertEqual(manifest["parent"]["artifacts"]["machine_state"]["path"], "child-machine-state")
            self.assertEqual(manifest["parent"]["artifacts"]["disk"]["path"], "parent.qcow2")
            self.assertEqual(manifest["disk"]["backing_path"], "../generation-a/parent.qcow2")
            self.assertEqual(validate_generation_manifest(output / "generation.json")["status"], "verified")
            (output / "result.json").write_text(
                json.dumps(
                    {
                        "guest": {"kind": "synthetic-initramfs"},
                        "source_template_qemu_command": ["-machine", "q35"],
                        "parent_ram": "RAM 73",
                        "parent_disk": "DISK 73",
                    }
                )
            )
            loaded = load_template_artifacts(output)
            self.assertEqual(loaded["ram"], output / "child-memory.img")
            self.assertEqual(loaded["machine_state"], output / "child-machine-state")
            self.assertEqual(loaded["disk"], output / "parent.qcow2")
            self.assertEqual(loaded["memory_size_bytes"], 256 * 1024 * 1024)
            self.assertEqual(loaded["qemu_command"], ["-machine", "q35"])
            self.assertEqual(loaded["initial_ram"], "RAM 73")
            self.assertEqual(loaded["initial_disk"], "DISK 73")


class DiskLineageTests(unittest.TestCase):
    def test_qcow2_overlay_backing_reference_survives_relocating_the_tree(self) -> None:
        import shutil
        import subprocess
        import tempfile

        if shutil.which("qemu-img") is None:
            self.skipTest("qemu-img is unavailable")
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "templates"
            parent = root / "generation-a"
            child = root / "generation-b"
            parent.mkdir(parents=True)
            child.mkdir()
            base = parent / "base.qcow2"
            subprocess.run(["qemu-img", "create", "-f", "qcow2", str(base), "1M"], check=True, capture_output=True)
            overlay = child / "parent.qcow2"

            make_overlay(overlay, base)
            self.assertEqual(backing_chain(overlay), [overlay.resolve(), base.resolve()])

            relocated = root.with_name("templates-moved")
            root.rename(relocated)
            moved_overlay = relocated / "generation-b/parent.qcow2"
            moved_base = relocated / "generation-a/base.qcow2"
            self.assertEqual(backing_chain(moved_overlay), [moved_overlay.resolve(), moved_base.resolve()])

    def test_new_overlay_extends_the_complete_parent_backing_chain(self) -> None:
        overlay = Path("generation-c/parent.qcow2")
        parent_chain = [
            Path("generation-b/parent.qcow2"),
            Path("generation-a/parent.qcow2"),
            Path("root/base.qcow2"),
        ]

        self.assertEqual(extend_backing_chain(overlay, parent_chain), [overlay, *parent_chain])


class AtomicPublicationTests(unittest.TestCase):
    def test_experiment_output_accepts_only_its_marked_precreated_stage(self) -> None:
        import json
        import tempfile

        with tempfile.TemporaryDirectory() as temporary:
            staging = Path(temporary) / ".dvm-stage"
            staging.mkdir()
            (staging / ".densevm-stage.json").write_text(
                json.dumps({"schema_version": 1, "project": "densevm-template-tree"})
            )

            _ensure_experiment_output(staging)

            self.assertTrue(staging.is_dir())
            unknown = Path(temporary) / "unrelated"
            unknown.mkdir()
            with self.assertRaisesRegex(ValueError, "not an owned staging directory"):
                _ensure_experiment_output(unknown)

    def test_staging_keeps_qmp_socket_path_under_linux_unix_limit(self) -> None:
        import tempfile

        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / ("o" * 80)
            measured: list[int] = []

            def build(staging: Path) -> dict[str, str]:
                measured.append(len(str(staging / "child-template.serial.sock").encode()))
                staging.mkdir(exist_ok=True)
                return {}

            publish_atomically(output, build)

            self.assertLess(measured[0], 108)

    def test_publishes_complete_directory_and_rewrites_staging_paths(self) -> None:
        import json
        import tempfile

        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "template"

            def build(staging: Path) -> dict[str, str]:
                staging.mkdir(exist_ok=True)
                (staging / "result.json").write_text(
                    json.dumps({"artifact": str(staging / "memory.img")})
                )
                (staging / "memory.img").write_bytes(b"RAM")
                return {"artifact": str(staging / "memory.img")}

            result = publish_atomically(output, build)

            self.assertEqual(result["artifact"], str(output / "memory.img"))
            self.assertEqual(json.loads((output / "result.json").read_text())["artifact"], str(output / "memory.img"))
            self.assertTrue((output / "memory.img").is_file())
            self.assertEqual(list(Path(temporary).glob(".dvm-*")), [])

    def test_failed_build_does_not_publish_a_partial_directory(self) -> None:
        import tempfile

        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "template"

            def fail(staging: Path) -> dict[str, str]:
                staging.mkdir(exist_ok=True)
                (staging / "partial").write_text("incomplete")
                raise RuntimeError("simulated experiment failure")

            with self.assertRaisesRegex(RuntimeError, "simulated experiment failure"):
                publish_atomically(output, fail)

            self.assertFalse(output.exists())
            self.assertEqual(list(Path(temporary).glob(".dvm-*")), [])

    def test_fsync_failure_does_not_publish_staging_directory(self) -> None:
        import tempfile
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "template"

            def build(staging: Path) -> dict[str, str]:
                staging.mkdir(exist_ok=True)
                (staging / "artifact").write_bytes(b"complete")
                return {}

            with (
                patch("probe.os.fsync", side_effect=OSError("sync failed")),
                self.assertRaisesRegex(OSError, "sync failed"),
            ):
                publish_atomically(output, build)

            self.assertFalse(output.exists())
            self.assertEqual(list(Path(temporary).glob(".dvm-*")), [])

    def test_publish_creates_and_syncs_missing_parent_chain(self) -> None:
        import tempfile

        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "new" / "nested" / "template"

            def build(staging: Path) -> dict[str, str]:
                staging.mkdir(exist_ok=True)
                (staging / "artifact").write_bytes(b"complete")
                return {}

            publish_atomically(output, build)

            self.assertEqual((output / "artifact").read_bytes(), b"complete")

    def test_parent_sync_failure_reports_visible_published_output(self) -> None:
        import tempfile
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "template"

            def build(staging: Path) -> dict[str, str]:
                staging.mkdir(exist_ok=True)
                (staging / "artifact").write_bytes(b"complete")
                return {}

            def fail_parent_sync(path: Path) -> None:
                if path == output.parent:
                    raise OSError("parent sync failed")

            with (
                patch("probe._fsync_directory", side_effect=fail_parent_sync),
                self.assertRaisesRegex(RuntimeError, "output was renamed to"),
            ):
                publish_atomically(output, build)

            self.assertEqual((output / "artifact").read_bytes(), b"complete")
            self.assertTrue((output / ".densevm-stage.json").exists())

    def test_recovery_lists_abandoned_staging_without_removing_it(self) -> None:
        import json
        import tempfile

        with tempfile.TemporaryDirectory() as temporary:
            parent = Path(temporary)
            staging = parent / ".dvm-abandoned"
            staging.mkdir()
            (staging / ".densevm-stage.json").write_text(
                json.dumps({"schema_version": 1, "project": "densevm-template-tree"})
            )
            (staging / "partial.img").write_bytes(b"partial")

            result = recover_staging(parent)

            self.assertEqual(result["staging_directories"], [str(staging)])
            self.assertEqual(result["removed"], [])
            self.assertTrue((staging / "partial.img").is_file())

    def test_recovery_removes_only_marked_staging_when_requested(self) -> None:
        import json
        import tempfile

        with tempfile.TemporaryDirectory() as temporary:
            parent = Path(temporary)
            marked = parent / ".dvm-abandoned"
            unknown = parent / ".dvm-unknown"
            marked.mkdir()
            unknown.mkdir()
            (marked / ".densevm-stage.json").write_text(
                json.dumps({"schema_version": 1, "project": "densevm-template-tree"})
            )
            (marked / "partial.img").write_bytes(b"partial")
            (unknown / "keep.txt").write_text("unrecognized")

            result = recover_staging(parent, remove=True)

            self.assertEqual(result["removed"], [str(marked)])
            self.assertEqual(result["unrecognized"], [str(unknown)])
            self.assertFalse(marked.exists())
            self.assertTrue((unknown / "keep.txt").is_file())

    def test_recovery_reports_staging_without_removing_it_from_cli(self) -> None:
        import contextlib
        import io
        import json
        import tempfile

        with tempfile.TemporaryDirectory() as temporary:
            staging = Path(temporary) / ".dvm-abandoned"
            staging.mkdir()
            (staging / ".densevm-stage.json").write_text(
                json.dumps({"schema_version": 1, "project": "densevm-template-tree"})
            )
            output = io.StringIO()

            with contextlib.redirect_stdout(output):
                status = main(["probe.py", "--recover-staging", temporary])

            self.assertEqual(status, 0)
            self.assertIn(str(staging), output.getvalue())
            self.assertTrue(staging.is_dir())

            with contextlib.redirect_stdout(io.StringIO()):
                status = main(["probe.py", "--recover-staging", temporary, "--remove-staging"])

            self.assertEqual(status, 0)
            self.assertFalse(staging.exists())

    def test_recovery_refuses_to_run_during_an_active_publication(self) -> None:
        import fcntl
        import os
        import tempfile

        with tempfile.TemporaryDirectory() as temporary:
            lock = Path(temporary) / ".densevm-template-tree.lock"
            descriptor = os.open(lock, os.O_CREAT | os.O_RDWR, 0o600)
            try:
                fcntl.flock(descriptor, fcntl.LOCK_EX)
                with self.assertRaisesRegex(RuntimeError, "another template-tree publication or recovery is active"):
                    recover_staging(Path(temporary), remove=True)
            finally:
                fcntl.flock(descriptor, fcntl.LOCK_UN)
                os.close(descriptor)

    def test_recovery_preserves_a_stage_referenced_by_a_live_process(self) -> None:
        import json
        import subprocess
        import tempfile
        import time

        with tempfile.TemporaryDirectory() as temporary:
            staging = Path(temporary) / ".dvm-active"
            staging.mkdir()
            (staging / ".densevm-stage.json").write_text(
                json.dumps({"schema_version": 1, "project": "densevm-template-tree"})
            )
            process = subprocess.Popen(
                [sys.executable, "-c", "import time; time.sleep(30)", str(staging)]
            )
            try:
                time.sleep(0.05)
                result = recover_staging(Path(temporary), remove=True)
                self.assertEqual(result["active"], [str(staging)])
                self.assertEqual(result["removed"], [])
                self.assertTrue(staging.is_dir())
            finally:
                process.terminate()
                process.wait(timeout=2)


if __name__ == "__main__":
    unittest.main()
