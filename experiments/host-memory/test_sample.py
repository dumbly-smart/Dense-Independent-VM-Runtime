import contextlib
import io
import json
import re
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import sample

MEMINFO = """\
MemTotal:       16065300 kB
MemFree:         {free} kB
MemAvailable:   {available} kB
SwapTotal:       {swap_total} kB
SwapFree:        {swap_free} kB
Buffers:          100092 kB
HugePages_Total:       0
"""


def synthetic(t, u, baseline=0, clone=0, foreign=0):
    return {
        "t": t, sample.U: u, "other_top_level_kb": 10.0, "foreign_qemu": foreign,
        "vms": {"baseline": baseline, "clone": clone},
    }


def measured(u):
    return {"status": "measured", f"median_{sample.U}": u, "median_other_top_level_kb": 0}


class FakeProcess:
    def __init__(self, host, seconds, exit_code):
        self.host, self.ends, self.exit_code = host, host.now + seconds, exit_code

    def poll(self):
        return None if self.host.now < self.ends else self.exit_code


class FakeHost:
    """A virtual-time host whose probe uses 5,000 kB of uncharged memory.

    The probe follows the shortest retained synthetic-guest run: all baseline VMs
    alive for 3.3 s, 2 s without them, then all clones for 3.5 s plus two holds.
    """

    def __init__(self, available=8_000_000, ksm="0\n", qemu=None, exit_code=0,
                 swap_total=8_388_608, swap_free=8_388_608):
        self.now = 100.0
        self.available, self.ksm, self.qemu = available, ksm, qemu or {}
        self.swap_total, self.swap_free = swap_total, swap_free
        self.exit_code = exit_code
        self.launched = []
        self.stopped = 0
        self.process = None

    def functions(self):
        return sample.Host(
            meminfo=self.meminfo, ksm_run=lambda: self.ksm, cgroups=self.cgroups,
            qemu_processes=self.qemu_processes, launch=self.launch, stop=self.stop,
            clock=lambda: self.now, sleep=self.sleep,
        )

    def probing(self):
        return self.process is not None and self.process.poll() is None

    def meminfo(self):
        free = 6_065_300 - (5_000 if self.probing() else 0)
        return MEMINFO.format(
            free=free, available=self.available,
            swap_total=self.swap_total, swap_free=self.swap_free,
        )

    def cgroups(self):
        return {sample.USER_SLICE_KEY: 3_000_000 * 1024, "b": 1_000_000 * 1024}

    def qemu_processes(self):
        if not self.probing():
            return self.qemu
        command = self.launched[-1]
        scratch, count = command[command.index("--out") + 1], int(command[command.index("--count") + 1])
        elapsed = self.now - self.started
        if 3.3 <= elapsed < 5.3:
            return {}
        role = "baseline" if elapsed < 3.3 else "clone"
        return {
            pid: f"qemu-system-x86_64 path={scratch}/{role}-{pid:03}.serial.sock,server=on"
            for pid in range(count)
        }

    def launch(self, command, log):
        self.launched.append(command)
        settle = int(command[command.index("--settle-secs") + 1]) if "--settle-secs" in command else 0
        self.started = self.now
        self.process = FakeProcess(self, 8.8 + 2 * settle, self.exit_code)
        return self.process

    def stop(self, process):
        self.stopped += 1

    def sleep(self, seconds):
        self.now += max(seconds, 0.001)


class SamplingTests(unittest.TestCase):
    def test_parse_meminfo_reads_kb_fields_and_skips_unitless_ones(self):
        fields = sample.parse_meminfo(MEMINFO.format(
            free=1693400, available=4726376,
            swap_total=8_388_608, swap_free=7_388_608,
        ))
        self.assertEqual(fields["MemTotal"], 16065300)
        self.assertEqual(fields["MemFree"], 1693400)
        self.assertEqual(fields["MemAvailable"], 4726376)
        self.assertEqual(fields["SwapTotal"], 8_388_608)
        self.assertEqual(fields["SwapFree"], 7_388_608)
        self.assertNotIn("HugePages_Total", fields)

    def test_parse_meminfo_rejects_missing_field(self):
        with self.assertRaisesRegex(ValueError, "MemFree"):
            sample.parse_meminfo("MemTotal: 10 kB\nMemAvailable: 5 kB\n")

    def test_sample_computes_h_c_and_u_in_kb(self):
        taken = sample.take_sample(FakeHost().functions())
        self.assertEqual(taken["h_kb"], 10_000_000)
        self.assertEqual(taken["c_kb"], 4_000_000)
        self.assertEqual(taken["U_uncharged_to_top_level_cgroups_kb"], 6_000_000)
        self.assertEqual(taken["swap_used_kb"], 0)

    def test_sample_records_swap_use(self):
        taken = sample.take_sample(
            FakeHost(swap_total=8_388_608, swap_free=7_000_000).functions()
        )
        self.assertEqual(taken["swap_total_kb"], 8_388_608)
        self.assertEqual(taken["swap_free_kb"], 7_000_000)
        self.assertEqual(taken["swap_used_kb"], 1_388_608)

    def test_user_slice_and_other_top_level_cgroups_are_separate_series(self):
        taken = sample.take_sample(FakeHost().functions())
        self.assertEqual(taken["user_slice_kb"], 3_000_000)
        self.assertEqual(taken["other_top_level_kb"], 1_000_000)

    def test_unreadable_cgroup_is_recorded_and_leaves_u_null(self):
        host = FakeHost().functions()
        host.cgroups = lambda: {sample.USER_SLICE_KEY: 1024, "b": "error: denied"}
        taken = sample.take_sample(host)
        self.assertIsNone(taken["c_kb"])
        self.assertIsNone(taken[sample.U])
        self.assertEqual(taken["user_slice_kb"], 1)
        self.assertEqual(taken["cgroup_bytes"]["b"], "error: denied")

    def test_read_children_sums_only_direct_children_and_reports_errors(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "memory.current").write_text("999\n")
            (root / "one/nested").mkdir(parents=True)
            (root / "one/memory.current").write_text("2048\n")
            (root / "one/nested/memory.current").write_text("1024\n")
            (root / "two").mkdir()
            values = sample.read_children(root)
        self.assertEqual(values[str(root / "one/memory.current")], 2048)
        self.assertTrue(values[str(root / "two/memory.current")].startswith("error:"))
        self.assertEqual(len(values), 2)

    def test_vms_are_counted_by_scratch_path_and_role(self):
        host = FakeHost().functions()
        host.qemu_processes = lambda: {
            1: "qemu-system-x86_64 path=/s/run/baseline-000.serial.sock,server=on",
            2: "qemu-system-x86_64 path=/s/run/clone-000.serial.sock,server=on",
            3: "qemu-system-x86_64 path=/s/run/clone-001.serial.sock,server=on",
            4: "qemu-system-x86_64 path=/s/run/template.serial.sock,server=on",
            5: "qemu-system-x86_64 path=/s/run-other/clone-000.serial.sock,server=on",
        }
        taken = sample.take_sample(host, Path("/s/run"))
        self.assertEqual(taken["vms"], {"baseline": 1, "clone": 2})
        self.assertEqual(taken["foreign_qemu"], 1)

    def test_sampling_rate_is_five_hz(self):
        fake, taken = FakeHost(), []
        start, end = sample.sample_while(fake.functions(), lambda: fake.now < 110 - 1e-6, taken.append)
        self.assertEqual(len(taken), 50)
        self.assertAlmostEqual(end - start, 10)


class AnalysisTests(unittest.TestCase):
    def test_window_trims_two_seconds_from_each_end(self):
        samples = [synthetic(float(t), 1000.0 if t < 2 or t > 8 else float(t)) for t in range(11)]
        stats = sample.window_stats(samples, (0.0, 10.0))
        self.assertEqual(stats["samples"], 7)
        self.assertEqual(tuple(stats[f"{name}_{sample.U}"] for name in ("min", "median", "max")), (2, 5, 8))

    def test_window_shorter_than_trim_is_unmeasured(self):
        stats = sample.window_stats([synthetic(1.0, 5.0)], (0.0, 3.0))
        self.assertEqual(stats["status"], "unmeasured")
        self.assertNotIn(f"median_{sample.U}", stats)
        row = sample.summarize([measured(100)], [{"windows": {"clone": stats}}])["probes"][0]
        self.assertIsNone(row["windows"]["clone"][f"delta_{sample.U}"])

    def test_baseline_trim_keeps_samples_from_the_shortest_possible_stage(self):
        # A 1 s idle sleep and a 1.5 s burn, observed up to one interval late at each end.
        samples = [synthetic(t * 0.2, 5.0) for t in range(12)]
        window = (0.0, 2.1)
        self.assertEqual(sample.window_stats(samples, window)["status"], "unmeasured")
        stats = sample.window_stats(samples, window, sample.TRIM_SECS["baseline"])
        self.assertEqual((stats["status"], stats["samples"]), ("measured", 2))

    def test_null_u_is_counted_and_never_treated_as_zero(self):
        stats = sample.window_stats([synthetic(3.0, None), synthetic(4.0, 8.0)], (0.0, 10.0))
        self.assertEqual(stats[f"median_{sample.U}"], 8)
        self.assertEqual(stats["samples_without_u"], 1)

    def test_vm_window_is_longest_unbroken_run_at_the_full_count(self):
        alive = [1, 2, 2, 1, 2, 2, 2, 0]
        samples = [synthetic(float(t), 0.0, clone=n) for t, n in enumerate(alive)]
        self.assertEqual(sample.vm_window(samples, "clone", 2), (4.0, 6.0))
        self.assertIsNone(sample.vm_window(samples, "baseline", 2))

    def test_delta_uses_preceding_idle_and_limit_is_largest_idle_change(self):
        idles = [measured(100), measured(130), measured(90)]
        probes = [
            {"block": 1, "count": 8, "windows": {"clone": measured(500)}},
            {"block": 1, "count": 16, "windows": {"clone": measured(150)}},
        ]
        result = sample.summarize(idles, probes)
        self.assertEqual(result[f"idle_to_idle_delta_{sample.U}"], [30, -40])
        self.assertEqual(result["detection_limit_kb"], 40)
        first, second = (row["windows"]["clone"] for row in result["probes"])
        self.assertEqual((first[f"delta_{sample.U}"], first["exceeds_detection_limit"]), (400, True))
        self.assertEqual((second[f"delta_{sample.U}"], second["exceeds_detection_limit"]), (20, False))

    def test_schedule_alternates_count_order(self):
        self.assertEqual(
            sample.schedule([8, 16], 3), [(1, 8), (1, 16), (2, 16), (2, 8), (3, 8), (3, 16)]
        )


class RefusalTests(unittest.TestCase):
    def refusal(self, **state):
        allow_swap = state.pop("allow_swap", False)
        with self.assertRaises(sample.Refused) as caught:
            sample.check_preconditions(FakeHost(**state).functions(), allow_swap)
        return str(caught.exception)

    def test_accepts_exact_memory_threshold(self):
        sample.check_preconditions(FakeHost(available=6_291_456).functions())

    def test_refuses_low_memory_running_qemu_and_active_ksm(self):
        self.assertIn("MemAvailable", self.refusal(available=6_291_455))
        self.assertIn("pid 42", self.refusal(qemu={42: "qemu-system-x86_64"}))
        self.assertIn("KSM", self.refusal(ksm="1\n"))

    def test_swap_mode_requires_physical_floor_and_combined_budget(self):
        sample.check_preconditions(
            FakeHost(available=5_000_000, swap_total=2_000_000, swap_free=1_291_456)
            .functions(), allow_swap=True,
        )
        self.assertIn(
            "swap-mode floor",
            self.refusal(allow_swap=True, available=2_097_151),
        )
        self.assertIn(
            "plus SwapFree",
            self.refusal(allow_swap=True, available=5_000_000, swap_free=1_291_455),
        )

    def test_swap_mode_refuses_when_swap_is_unavailable(self):
        fake = FakeHost().functions()
        fake.meminfo = lambda: MEMINFO.format(
            free=6_065_300, available=5_000_000,
            swap_total=0, swap_free=0,
        ).replace("SwapFree:        0 kB\n", "")
        with self.assertRaisesRegex(sample.Refused, "SwapFree is unavailable"):
            sample.check_preconditions(fake, allow_swap=True)

    def test_refuses_when_ksm_state_is_unreadable(self):
        host = FakeHost().functions()

        def unreadable():
            raise FileNotFoundError("no ksm")

        host.ksm_run = unreadable
        with self.assertRaisesRegex(sample.Refused, "cannot read KSM"):
            sample.check_preconditions(host)


class CommandLineTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.out = self.root / "run"

    def run_main(self, fake, *extra):
        self.stdout, self.stderr = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(self.stdout), contextlib.redirect_stderr(self.stderr):
            return sample.main(
                ["--out", str(self.out), "--scratch-root", str(self.root), *extra],
                fake.functions(),
            )

    def test_swap_mode_stops_probe_over_additional_swap_cap(self):
        fake = FakeHost()
        original_meminfo = fake.meminfo

        def pressured_meminfo():
            content = original_meminfo()
            if fake.probing():
                used = sample.MAX_ADDITIONAL_SWAP_KB + 1
                content = content.replace(
                    f"SwapFree:        {fake.swap_free} kB",
                    f"SwapFree:        {fake.swap_total - used} kB",
                )
            return content

        fake.meminfo = pressured_meminfo
        code = self.run_main(
            fake, "--execute", "--allow-swap", "--counts", "2", "--blocks", "1",
            "--null-secs", "6",
        )
        self.assertEqual(code, 1)
        self.assertEqual(len(fake.launched), 1)
        self.assertEqual(fake.stopped, 1)
        summary = json.loads((self.out / "summary.json").read_text())
        self.assertEqual(summary["allow_swap"], True)
        self.assertIn("above the 2097152 kB limit", summary["error"])
        self.assertEqual(summary["status"], "incomplete")

    def test_default_mode_prints_plan_and_launches_nothing(self):
        fake = FakeHost(available=1, qemu={42: "qemu-system-x86_64"})
        self.assertEqual(self.run_main(fake), 0)
        self.assertEqual(fake.launched, [])
        self.assertFalse(self.out.exists())
        plan = self.stdout.getvalue()
        self.assertEqual(len(re.findall(r"run-probe\.sh --out", plan)), 12)
        self.assertEqual(plan.count("--settle-secs 10"), 12)
        self.assertIn("would be refused", plan)

    def test_refuses_to_overwrite_existing_directory(self):
        self.out.mkdir()
        fake = FakeHost()
        with self.assertRaises(SystemExit) as caught:
            self.run_main(fake, "--execute")
        self.assertEqual(caught.exception.code, 2)
        self.assertIn("already exists", self.stderr.getvalue())
        self.assertEqual(fake.launched, [])
        self.assertEqual(list(self.out.iterdir()), [])

    def test_failed_precondition_exits_before_any_probe_or_output(self):
        fake = FakeHost(ksm="1\n")
        self.assertEqual(self.run_main(fake, "--execute"), 3)
        self.assertEqual(fake.launched, [])
        self.assertFalse(self.out.exists())

    def test_execute_writes_samples_and_summary(self):
        fake = FakeHost()
        code = self.run_main(fake, "--execute", "--counts", "2,3", "--blocks", "2", "--null-secs", "6")
        self.assertEqual(code, 0)
        counts = [command[command.index("--count") + 1] for command in fake.launched]
        self.assertEqual(counts, ["2", "3", "3", "2"])
        self.assertEqual(
            fake.launched[0][3:],
            ["--count", "2", "--skip-guest-oom", "--divergence-percent", "0",
             "--vcpus", "1", "--ram-mib", "128", "--settle-secs", "10"],
        )
        summary = json.loads((self.out / "summary.json").read_text())
        self.assertEqual(summary["status"], "complete")
        self.assertEqual(len(summary["idle_windows"]), 5)
        self.assertEqual(summary["detection_limit_kb"], 0)
        self.assertEqual(summary["top_level_cgroups"], [sample.USER_SLICE_KEY, "b"])
        for probe in summary["probes"]:
            for stats in probe["windows"].values():
                self.assertEqual(stats[f"delta_{sample.U}"], 5_000)
        samples = [json.loads(line) for line in (self.out / "samples.jsonl").read_text().splitlines()]
        self.assertEqual(samples[0]["phase"], "idle-00")
        text = (self.out / "summary.md").read_text()
        self.assertIn("Detection limit", text)
        self.assertNotIn("Unmeasured windows", text)

    def test_empty_clone_window_is_reported_as_unmeasured_not_zero(self):
        self.run_main(
            FakeHost(), "--execute", "--counts", "2", "--blocks", "1", "--null-secs", "6",
            "--settle-secs", "0",
        )
        clone = json.loads((self.out / "summary.json").read_text())["probes"][0]["windows"]["clone"]
        self.assertEqual((clone["status"], clone["samples"]), ("unmeasured", 0))
        self.assertIsNone(clone[f"delta_{sample.U}"])
        self.assertIsNone(clone["exceeds_detection_limit"])
        self.assertIn(
            "| restored clones | 0 | UNKNOWN | UNKNOWN | UNKNOWN | UNKNOWN | UNKNOWN |",
            (self.out / "summary.md").read_text(),
        )

    def test_failed_probe_stops_the_schedule(self):
        fake = FakeHost(exit_code=1)
        self.assertEqual(self.run_main(fake, "--execute", "--null-secs", "6"), 1)
        self.assertEqual(len(fake.launched), 1)
        self.assertEqual(fake.stopped, 1)
        summary = json.loads((self.out / "summary.json").read_text())
        self.assertEqual(summary["status"], "incomplete")
        self.assertIn("exited 1", summary["error"])


if __name__ == "__main__":
    unittest.main()
