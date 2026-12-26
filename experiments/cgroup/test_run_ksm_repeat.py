import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

WRAPPER = Path(__file__).with_name("run-ksm-repeat.sh")


class RunKsmRepeatTests(unittest.TestCase):
    def forwarded(self, *extra: str) -> list[str]:
        """Run the real wrapper against a stub repeat.py and stand-in cgroup files."""
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            cgroup_root = root / "cgroup"
            parent = cgroup_root / "delegated"
            (parent / "session").mkdir(parents=True)
            (parent / "cgroup.subtree_control").write_text("cpu memory pids\n")
            membership = root / "membership"
            membership.write_text("0::/delegated/session\n")

            source = WRAPPER.read_text()
            for host_path, stand_in in (
                ("/proc/self/cgroup", membership),
                ("/sys/fs/cgroup", cgroup_root),
            ):
                self.assertIn(host_path, source)
                source = source.replace(host_path, str(stand_in))
            wrapper = root / "experiments" / "cgroup" / WRAPPER.name
            wrapper.parent.mkdir(parents=True)
            wrapper.write_text(source)

            stub = root / "experiments" / "ksm" / "repeat.py"
            stub.parent.mkdir()
            stub.write_text(
                f"#!{sys.executable}\n"
                "import json, os, sys\n"
                "print(json.dumps({'argv': sys.argv[1:],"
                " 'parent': os.environ['DENSEVM_CGROUP_PARENT_PATH']}))\n"
            )
            stub.chmod(0o755)
            result = subprocess.run(
                ["bash", str(wrapper), "--out", str(root / "out"), *extra],
                capture_output=True, text=True, check=False,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            call = json.loads(result.stdout)
            self.assertEqual(call["parent"], str(parent))
            self.assertEqual(call["argv"][:2], ["--out", str(root / "out")])
            return call["argv"][2:]

    def test_forwards_divergence_options_unchanged(self) -> None:
        options = [
            "--divergence-all", "--divergence-content", "shared", "--settle-secs", "30",
        ]
        self.assertEqual(self.forwarded(*options), options)

    def test_adds_no_divergence_options_by_default(self) -> None:
        self.assertEqual(self.forwarded("--runs", "2"), ["--runs", "2"])


if __name__ == "__main__":
    unittest.main()
