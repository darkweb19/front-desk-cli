"""Contract tests for the native package names and source identity."""

import importlib.util
import json
import re
from pathlib import Path
from string import Template
import sys
import tempfile
import unittest
from unittest.mock import patch


spec = importlib.util.spec_from_file_location(
    "package_frontdesk", Path(__file__).with_name("package-frontdesk.py")
)
packager = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = packager
spec.loader.exec_module(packager)


class NativePackageTests(unittest.TestCase):
    def test_installers_offer_libreoffice(self):
        desktop = Path(__file__).parents[1] / "crates" / "frontdesk-desktop"
        bundle = json.loads((desktop / "tauri.conf.json").read_text())["bundle"]
        hooks = desktop / bundle["windows"]["nsis"]["installerHooks"]
        self.assertIn("!macro NSIS_HOOK_POSTINSTALL", hooks.read_text())
        self.assertIn("libreoffice-writer", bundle["linux"]["deb"]["recommends"])

    def test_macos_libreoffice_pin_matches_in_app_setup(self):
        root = Path(__file__).parents[1]
        workflow = (root / ".github" / "workflows" / "frontdesk-packages.yml").read_text()
        office = (root / "crates" / "frontdesk-desktop" / "src" / "office_setup.rs").read_text()
        version = re.search(r"^\s*version=(\d[\d.]*)\s*$", workflow, re.MULTILINE)
        checksums = re.findall(r"checksum=([0-9a-f]{64})\b", workflow)
        self.assertIsNotNone(version)
        self.assertEqual(len(checksums), 2)
        self.assertIn(version.group(1), office)
        for checksum in checksums:
            self.assertIn(checksum, office)
        sources = re.findall(r'"(https://[\w.]+\.documentfoundation\.org/[^"]+)"', workflow)
        self.assertEqual(len(sources), 2)
        for architecture, suffix in (("x86_64", "x86-64"), ("aarch64", "aarch64")):
            for source in sources:
                url = Template(source).substitute(
                    version=version.group(1),
                    release=version.group(1).rpartition(".")[0],
                    architecture=architecture,
                    image_suffix=suffix,
                )
                self.assertIn(f'"{url}"', office)

    def test_native_build_compiles_both_binaries_in_the_same_tauri_invocation(self):
        target = "x86_64-pc-windows-msvc"
        with patch.object(packager.shutil, "which", return_value="npm"), patch.object(
            packager.subprocess, "run"
        ) as run:
            packager.build(target, "windows")
        run.assert_called_once_with(
            [
                "npm", "run", "tauri", "--", "build", "--target", target,
                "--bundles", "nsis", "--ci", "--", "--locked",
                "--package", "frontdesk-desktop", "--package", "frontdesk-cli",
            ],
            cwd=packager.FRONTEND, check=True, timeout=1800,
        )

    def test_native_names_cover_all_supported_targets(self):
        self.assertEqual(
            {target: packager.native_installer_name(target) for target in packager.TARGETS},
            {
                "x86_64-unknown-linux-gnu": "frontdesk-x86_64-unknown-linux-gnu.deb",
                "aarch64-unknown-linux-gnu": "frontdesk-aarch64-unknown-linux-gnu.deb",
                "x86_64-apple-darwin": "frontdesk-x86_64-apple-darwin.dmg",
                "aarch64-apple-darwin": "frontdesk-aarch64-apple-darwin.dmg",
                "x86_64-pc-windows-msvc": "frontdesk-x86_64-pc-windows-msvc-setup.exe",
            },
        )

    def test_checksum_names_the_staged_installer(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            source = folder / "tauri-installer.exe"
            source.write_bytes(b"installer data")
            name = "frontdesk-x86_64-pc-windows-msvc-setup.exe"
            digest = packager.stage_artifact(source, folder, name)
            self.assertEqual((folder / name).read_bytes(), source.read_bytes())
            self.assertEqual((folder / f"{name}.sha256").read_text(), f"{digest}  {name}\n")

    def test_revision_is_optional_for_local_builds(self):
        with patch.object(packager, "capture") as capture:
            packager.validate_build_revision(None)
            capture.assert_not_called()

    def test_revision_must_be_full_lowercase_and_match_a_clean_checkout(self):
        revision = "1a" * 20
        for invalid in ("", "a" * 39, "A" * 40, "z" * 40):
            with self.subTest(invalid=invalid):
                with self.assertRaisesRegex(RuntimeError, "full lowercase"):
                    packager.validate_build_revision(invalid)
        with patch.object(packager, "capture", return_value="b" * 40):
            with self.assertRaisesRegex(RuntimeError, "does not match"):
                packager.validate_build_revision(revision)
        with patch.object(packager, "capture", side_effect=[revision, " M Cargo.toml"]):
            with self.assertRaisesRegex(RuntimeError, "clean checkout"):
                packager.validate_build_revision(revision)
        with patch.object(packager, "capture", side_effect=[revision, ""]):
            packager.validate_build_revision(revision)

    def test_packaged_desktop_reports_the_exact_embedded_revision(self):
        revision = "ab" * 20
        with patch.object(packager, "capture", return_value=revision):
            packager.verify_desktop_revision(Path("desktop"), Path("work"), {}, revision)
        for actual in ("", "b" * 40, "unknown"):
            with self.subTest(actual=actual), patch.object(packager, "capture", return_value=actual):
                with self.assertRaisesRegex(RuntimeError, "does not report build revision"):
                    packager.verify_desktop_revision(Path("desktop"), Path("work"), {}, revision)
        with patch.object(packager, "capture", return_value="unknown"):
            packager.verify_desktop_revision(Path("desktop"), Path("work"), {}, None)


if __name__ == "__main__":
    unittest.main()
