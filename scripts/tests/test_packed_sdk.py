"""Exercise the packed entry point up to exec, without Cargo or child processes."""
import json
import os
from pathlib import Path
import runpy
import sys
import unittest
from unittest.mock import mock_open, patch


script = Path(__file__).parents[1] / "pack/hgl-tests"
harness = "target/debug/tests/hgl_cli-test-hgraph"


class PackedSdk(unittest.TestCase):
    def dispatch(self, platform, flags, arguments, expected, runner="scripts/sdk_pool.py"):
        root = script.resolve().parent
        tree = root / "xxxx"
        manifest = {
            "place": str(tree),
            "binaries": [],
            "programs": [{"program": "other/hgl_cli-test-check"}, {"program": harness}],
        }
        with patch("builtins.open", mock_open(read_data=json.dumps(manifest))), \
                patch.object(os, "rename"), patch.object(os, "makedirs"), \
                patch.object(os, "chdir") as chdir, patch.object(os, "execv", side_effect=SystemExit) as execute, \
                patch.object(sys, "platform", platform), patch.object(sys, "argv", [str(script), *arguments]), \
                patch.dict(os.environ, CMAKE_BUILD_PARALLEL_LEVEL="12", HGL_CPP_FLAGS=flags):
            with self.assertRaises(SystemExit):
                runpy.run_path(str(script))
        chdir.assert_called_once_with(str(tree))
        execute.assert_called_once_with(sys.executable, [sys.executable, runner, *expected])

    def test_gate_and_full_keep_the_platform_case_limits(self):
        for platform, cases in [("linux", "8"), ("darwin", "12")]:
            for flags in ("", "-fsanitize=address,undefined"):
                for selection in ("gate", "full"):
                    with self.subTest(platform=platform, flags=flags, selection=selection):
                        self.dispatch(platform, flags, ["sdk", selection],
                                      ["12", cases, "--" + selection, "--packed", harness])

    def test_plain_pools_include_core_and_only_linux_workspace_checks_lists(self):
        for platform, cases in [("linux", "8"), ("darwin", "12")]:
            for selection in ("gate", "full"):
                self.dispatch(platform, "", ["sdk-core", selection],
                              ["12", cases, "--" + selection, "--with-core", "--packed", harness])
            for command in ("workspace", "all"):
                args = ["--packed", "target/debug/programs.json"]
                if platform == "linux" and command == "workspace":
                    args.append("--check-lists")
                self.dispatch(platform, "", [command], args, "scripts/run-test-programs")

    def test_core_commands_keep_their_arguments_and_one_implicit_slot(self):
        command = ["target/debug/hgl_build_tool", "check-core", "target/debug/hgl", "spec/hgl_core"]
        for platform, flags in [("linux", ""), ("darwin", ""), ("darwin", "-fsanitize=address,undefined")]:
            with self.subTest(platform=platform, flags=flags):
                self.dispatch(platform, flags, ["pool", *command], ["12", "1", "--command", *command])


if __name__ == "__main__":
    unittest.main()
