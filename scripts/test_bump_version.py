#!/usr/bin/env python3
"""Unit tests for scripts/bump_version.py."""

from __future__ import annotations

import pathlib
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

import bump_version  # noqa: E402


class TestDetectBump(unittest.TestCase):
    def test_explicit_tags(self) -> None:
        self.assertEqual(bump_version.detect_bump("feat!: break API #major"), "major")
        self.assertEqual(bump_version.detect_bump("feat: add view #minor"), "minor")
        self.assertEqual(bump_version.detect_bump("fix: typo #patch"), "patch")

    def test_defaults_to_minor(self) -> None:
        self.assertEqual(bump_version.detect_bump("feat: add about screen (#33)"), "minor")
        self.assertEqual(bump_version.detect_bump(""), "minor")

    def test_case_insensitive(self) -> None:
        self.assertEqual(bump_version.detect_bump("chore: release #MAJOR"), "major")
        self.assertEqual(bump_version.detect_bump("fix: edge case #Patch"), "patch")
        self.assertEqual(bump_version.detect_bump("feat: polish #MiNoR"), "minor")

    def test_precedence(self) -> None:
        self.assertEqual(bump_version.detect_bump("mix #patch and #major (#10)"), "major")
        self.assertEqual(bump_version.detect_bump("mix #patch and #minor"), "minor")
        self.assertEqual(bump_version.detect_bump("#minor #major #patch"), "major")

    def test_punctuation_boundaries_and_no_false_positives(self) -> None:
        self.assertEqual(bump_version.detect_bump("fix(#patch): trailing comma"), "patch")
        self.assertEqual(bump_version.detect_bump("breaking [#major]!"), "major")
        self.assertEqual(bump_version.detect_bump("issue #123 and PR #456"), "minor")
        self.assertEqual(bump_version.detect_bump("foo#major bar#patch"), "minor")
        self.assertEqual(bump_version.detect_bump("#majorversion #patched #minors"), "minor")


class TestBumpSemver(unittest.TestCase):
    def test_bumps(self) -> None:
        self.assertEqual(bump_version.bump_semver("0.1.0", "major"), "1.0.0")
        self.assertEqual(bump_version.bump_semver("1.2.3", "major"), "2.0.0")
        self.assertEqual(bump_version.bump_semver("0.1.0", "minor"), "0.2.0")
        self.assertEqual(bump_version.bump_semver("1.2.3", "minor"), "1.3.0")
        self.assertEqual(bump_version.bump_semver("0.1.0", "patch"), "0.1.1")
        self.assertEqual(bump_version.bump_semver("1.2.3", "patch"), "1.2.4")

    def test_invalid_inputs(self) -> None:
        with self.assertRaises(ValueError):
            bump_version.bump_semver("v0.1.0", "patch")
        with self.assertRaises(ValueError):
            bump_version.bump_semver("0.1", "minor")
        with self.assertRaises(ValueError):
            bump_version.bump_semver("0.1.0", "beta")


class TestFileUpdates(unittest.TestCase):
    def test_update_workspace_version_preserves_dependencies(self) -> None:
        cargo_toml = (
            "[workspace]\n"
            'resolver = "3"\n\n'
            "[workspace.package]\n"
            'version = "0.1.0"\n'
            'edition = "2024"\n\n'
            "[workspace.dependencies]\n"
            'version = "9.9.9"\n'
            'serde = "1.0.229"\n'
        )
        self.assertEqual(bump_version.read_workspace_version(cargo_toml), "0.1.0")
        updated = bump_version.update_workspace_version(cargo_toml, "0.2.0")
        self.assertIn('[workspace.package]\nversion = "0.2.0"\n', updated)
        self.assertIn('[workspace.dependencies]\nversion = "9.9.9"\n', updated)

    def test_update_cargo_lock_only_touches_workspace_crates(self) -> None:
        lock = (
            "version = 4\n\n"
            "[[package]]\n"
            'name = "anyhow"\n'
            'version = "1.0.104"\n\n'
            "[[package]]\n"
            'name = "csv-validate-cli"\n'
            'version = "0.1.0"\n\n'
            "[[package]]\n"
            'name = "csv-validate-core"\n'
            'version = "0.1.0"\n\n'
            "[[package]]\n"
            'name = "csv-validate-gui"\n'
            'version = "0.1.0"\n\n'
            "[[package]]\n"
            'name = "serde"\n'
            'version = "1.0.229"\n'
        )
        updated = bump_version.update_cargo_lock(lock, bump_version.WORKSPACE_PACKAGES, "0.2.0")
        self.assertIn('name = "anyhow"\nversion = "1.0.104"', updated)
        self.assertIn('name = "serde"\nversion = "1.0.229"', updated)
        for pkg in ("csv-validate-cli", "csv-validate-core", "csv-validate-gui"):
            self.assertIn(f'name = "{pkg}"\nversion = "0.2.0"', updated)

    def test_prepend_changelog_and_clean_tags(self) -> None:
        existing = (
            "# Changelog\n\n"
            "Intro paragraph.\n\n"
            "## [0.1.0] - 2026-12-23\n\n"
            "- Initial release\n"
        )
        updated = bump_version.prepend_changelog(
            existing,
            "0.2.0",
            "2026-12-24",
            ["feat(gui): add About page #minor (#33)", "fix: typo #PATCH"],
        )
        expected_new = (
            "## [0.2.0] - 2026-12-24\n\n"
            "- feat(gui): add About page (#33)\n"
            "- fix: typo\n\n"
            "## [0.1.0] - 2026-12-23\n"
        )
        self.assertIn(expected_new, updated)
        self.assertTrue(updated.startswith("# Changelog\n\nIntro paragraph.\n\n## [0.2.0]"))

    def test_prepend_changelog_rejects_duplicate_version(self) -> None:
        existing = (
            "# Changelog\n\n"
            "## [0.2.0] - 2026-12-24\n\n"
            "- Already released\n"
        )
        with self.assertRaises(ValueError):
            bump_version.prepend_changelog(existing, "0.2.0", "2026-12-25", ["Duplicate"])


class TestCliEndToEnd(unittest.TestCase):
    def test_cli_updates_temp_repo_and_writes_github_output(self) -> None:
        script = pathlib.Path(__file__).resolve().parent / "bump_version.py"
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            (root / "Cargo.toml").write_text(
                '[workspace.package]\nversion = "0.1.0"\nedition = "2024"\n',
                encoding="utf-8",
            )
            (root / "Cargo.lock").write_text(
                '[[package]]\nname = "csv-validate-core"\nversion = "0.1.0"\n\n'
                '[[package]]\nname = "csv"\nversion = "1.3.0"\n',
                encoding="utf-8",
            )
            (root / "CHANGELOG.md").write_text(
                "# Changelog\n\n## [0.1.0] - 2026-12-23\n\n- Initial\n",
                encoding="utf-8",
            )
            gh_out = root / "gh_output.txt"

            result = subprocess.run(
                [
                    sys.executable,
                    str(script),
                    "--repo-root",
                    str(root),
                    "--message",
                    "fix: correct delimiter handling #patch (#42)",
                    "--date",
                    "2026-12-24",
                    "--github-output",
                    str(gh_out),
                ],
                check=True,
                capture_output=True,
                text=True,
            )
            self.assertIn("new_version=0.1.1", result.stdout)
            self.assertIn('version = "0.1.1"', (root / "Cargo.toml").read_text(encoding="utf-8"))
            lock_text = (root / "Cargo.lock").read_text(encoding="utf-8")
            self.assertIn('name = "csv-validate-core"\nversion = "0.1.1"', lock_text)
            self.assertIn('name = "csv"\nversion = "1.3.0"', lock_text)
            changelog_text = (root / "CHANGELOG.md").read_text(encoding="utf-8")
            self.assertIn("## [0.1.1] - 2026-12-24", changelog_text)
            self.assertIn("- fix: correct delimiter handling (#42)", changelog_text)
            self.assertEqual(
                gh_out.read_text(encoding="utf-8"),
                "old_version=0.1.0\nnew_version=0.1.1\nbump_kind=patch\ntag=v0.1.1\n",
            )

    def test_cli_bump_override_and_explicit_version(self) -> None:
        script = pathlib.Path(__file__).resolve().parent / "bump_version.py"
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            (root / "Cargo.toml").write_text(
                '[workspace.package]\nversion = "0.3.0"\nedition = "2024"\n',
                encoding="utf-8",
            )
            (root / "Cargo.lock").write_text(
                '[[package]]\nname = "csv-validate-core"\nversion = "0.3.0"\n',
                encoding="utf-8",
            )
            (root / "CHANGELOG.md").write_text(
                "# Changelog\n\n## [0.3.0] - 2026-12-27\n\n- Existing\n",
                encoding="utf-8",
            )

            # --bump patch overrides #major in --message
            res_bump = subprocess.run(
                [
                    sys.executable,
                    str(script),
                    "--repo-root",
                    str(root),
                    "--message",
                    "feat!: big change #major",
                    "--bump",
                    "patch",
                    "--date",
                    "2026-12-28",
                ],
                check=True,
                capture_output=True,
                text=True,
            )
            self.assertIn("bump_kind=patch", res_bump.stdout)
            self.assertIn("new_version=0.3.1", res_bump.stdout)
            self.assertIn('version = "0.3.1"', (root / "Cargo.toml").read_text(encoding="utf-8"))

            # --version sets an explicit version
            res_ver = subprocess.run(
                [
                    sys.executable,
                    str(script),
                    "--repo-root",
                    str(root),
                    "--version",
                    "2.5.0",
                    "--entry",
                    "Explicit release",
                    "--date",
                    "2026-12-29",
                ],
                check=True,
                capture_output=True,
                text=True,
            )
            self.assertIn("bump_kind=explicit", res_ver.stdout)
            self.assertIn("new_version=2.5.0", res_ver.stdout)
            self.assertIn("tag=v2.5.0", res_ver.stdout)
            self.assertIn('version = "2.5.0"', (root / "Cargo.toml").read_text(encoding="utf-8"))

            # Invalid explicit versions and equal-to-current fail non-zero
            for bad_ver in ("v2.5.0", "1.2", "2.5.0"):
                res_bad = subprocess.run(
                    [
                        sys.executable,
                        str(script),
                        "--repo-root",
                        str(root),
                        "--version",
                        bad_ver,
                    ],
                    capture_output=True,
                    text=True,
                )
                self.assertNotEqual(res_bad.returncode, 0)


if __name__ == "__main__":
    unittest.main()
