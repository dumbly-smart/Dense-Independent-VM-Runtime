import argparse
import importlib.util
import sys
import unittest
from pathlib import Path

MODULE = Path(__file__).with_name("divergence_sweep.py")
SPEC = importlib.util.spec_from_file_location("densevm_ksm_divergence_sweep", MODULE)
sweep = importlib.util.module_from_spec(SPEC)
assert SPEC and SPEC.loader
SPEC.loader.exec_module(sweep)


class DivergenceSweepCommandTests(unittest.TestCase):
    def test_percentage_subset_is_validated_and_preserves_order(self):
        self.assertEqual(sweep.parse_percentages("50, 100"), (50, 100))
        self.assertEqual(sweep.parse_percentages(None), (0, 5, 10, 25, 50, 100))
        with self.assertRaises(argparse.ArgumentTypeError):
            sweep.parse_percentages("50,50")
        with self.assertRaises(argparse.ArgumentTypeError):
            sweep.parse_percentages("20")

    def test_balanced_order_and_sudo_options_reach_each_repeat(self):
        command = sweep.build_repeat_command(Path("point"), 6, 8, 25, True, True)
        self.assertEqual(command[:3], [sys.executable, str(sweep.REPEATER), "--out"])
        self.assertIn("--divergence-percent", command)
        self.assertEqual(command[command.index("--divergence-percent") + 1], "25")
        self.assertIn("--sudo-ksm", command)
        self.assertIn("--alternate-order", command)

    def test_default_order_remains_control_first(self):
        command = sweep.build_repeat_command(Path("point"), 3, 2, 0, False, False)
        self.assertNotIn("--sudo-ksm", command)
        self.assertNotIn("--alternate-order", command)


if __name__ == "__main__":
    unittest.main()
