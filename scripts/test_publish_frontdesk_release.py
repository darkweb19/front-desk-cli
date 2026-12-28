"""Exercise the release contract without publishing to GitHub."""

import importlib.util
import io
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch


spec = importlib.util.spec_from_file_location(
    "publish_frontdesk_release", Path(__file__).with_name("publish-frontdesk-release.py")
)
publisher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(publisher)
package_spec = importlib.util.spec_from_file_location(
    "package_frontdesk_for_release", Path(__file__).with_name("package-frontdesk.py")
)
packager = importlib.util.module_from_spec(package_spec)
sys.modules[package_spec.name] = packager
package_spec.loader.exec_module(packager)
REVISION = "1a" * 20
TAG = f"desktop-main-{REVISION}"
VERSION = "1.2.3"


class FakeGitHub:
    repository = "owner/repository"

    def __init__(self):
        self.releases = []
        self.comparisons = {}
        self.ref = None
        self.release = None
        self.latest = {"tag_name": "v1.0.4"}
        self.compare_status = None
        self.assets = []
        self.calls = []
        self.fail_upload = False
        self.runs = [{"head_sha": REVISION, "head_branch": "main", "event": "push",
                      "status": "completed", "conclusion": "success"}]

    def get(self, path, allow_missing=False):
        if path.startswith("actions/workflows/frontdesk-rust.yml/runs?"):
            return {"workflow_runs": self.runs}
        if path == f"git/ref/tags/{TAG}":
            return self.ref
        if path == f"releases/tags/{TAG}":
            return self.release
        if path == "releases/latest":
            return self.latest
        if path == "releases?per_page=100&page=1":
            return self.releases
        if path in self.comparisons:
            return self.comparisons[path]
        if path.startswith("compare/"):
            return {"status": self.compare_status}
        if path == "releases/123/assets?per_page=100":
            return list(self.assets)
        raise AssertionError(path)

    def post(self, path, payload):
        self.calls.append(("post", path, payload))
        if path == "git/refs":
            self.ref = {"object": {"type": "commit", "sha": payload["sha"]}}
            return self.ref
        if path == "releases":
            self.release = {"id": 123, **payload}
            return dict(self.release)
        raise AssertionError(path)

    def upload(self, release_id, path):
        self.calls.append(("upload", path.name))
        if self.fail_upload:
            raise RuntimeError("upload failed")
        self.assets.append({
            "name": path.name,
            "state": "uploaded",
            "size": path.stat().st_size,
            "digest": f"sha256:{publisher.file_digest(path)}",
        })

    def patch(self, path, payload):
        self.calls.append(("patch", path, payload))
        self.release.update(payload)
        if payload["make_latest"] == "true":
            self.latest = dict(self.release)
        return dict(self.release)


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.directory = Path(self.temp.name)
        for name in publisher.INSTALLERS:
            path = self.directory / name
            path.write_bytes(f"installer {name}".encode("ascii"))
            digest = publisher.file_digest(path)
            (self.directory / f"{name}.sha256").write_bytes(f"{digest}  {name}\n".encode("ascii"))
        self.assets = publisher.validate_assets(self.directory)
        legacy_directory = self.directory / "legacy"
        legacy_directory.mkdir()
        lines = []
        for name in publisher.LEGACY_BINARIES:
            path = legacy_directory / name
            path.write_bytes(f"legacy {name}".encode("ascii"))
            lines.append(f"{publisher.file_digest(path)}  {name}\n")
        (legacy_directory / "SHA256SUMS").write_bytes("".join(lines).encode("ascii"))
        self.legacy_directory = legacy_directory
        self.assets.update(publisher.validate_legacy_assets(legacy_directory))
        self.api = FakeGitHub()

    def test_release_names_match_every_packager_target(self):
        self.assertEqual(set(publisher.INSTALLERS),
                         {packager.native_installer_name(target) for target in packager.TARGETS})

    def test_next_title_advances_the_highest_published_frontdesk_number(self):
        first_page = [
            {"tag_name": "desktop-main-new", "name": "FrontDesk v0.2.9", "draft": False},
            {"tag_name": "frontdesk-v0.2.0", "name": "FrontDesk v0.2.8", "draft": False},
            {"tag_name": "desktop-main-draft", "name": "FrontDesk v9.9.9", "draft": True},
        ] + [{"tag_name": "v1.0.4", "name": "v1.0.4", "draft": False}] * 97
        second_page = [{"tag_name": "desktop-main-old", "name": "FrontDesk v0.2.10", "draft": False}]
        with patch.object(self.api, "get", side_effect=[first_page, second_page]) as get:
            self.assertEqual(publisher.next_release_title(self.api, "0.2.0"), "FrontDesk v0.2.11")
            self.assertEqual(get.call_count, 2)
        with patch.object(self.api, "get", return_value=second_page):
            self.assertEqual(publisher.next_release_title(self.api, "0.3.0"), "FrontDesk v0.3.0")

    def add_previous_release(self, tag, status, subjects=(), total=None):
        self.api.releases.append({"tag_name": tag, "name": "FrontDesk v0.2.9", "draft": False})
        self.api.comparisons[f"compare/{tag}...{REVISION}"] = {
            "status": status, "ahead_by": len(subjects), "total_commits": total or len(subjects),
            "commits": [{"sha": f"{index:040x}", "parents": [{}] * (2 if subject.startswith("Merge") else 1),
                         "commit": {"message": f"{subject}\n\nDetails."}}
                        for index, subject in enumerate(subjects, 1)],
        }

    def test_notes_group_the_changes_since_the_previous_release(self):
        self.add_previous_release("desktop-main-old", "ahead", [
            "feat(ui): set shift times in presets", "fix(report)!: print `HH:MM` for @someone",
            "docs: explain shift times", "Merge branch 'topic'", "Tidy <b>rules",
        ])
        notes = publisher.release_notes(self.api, REVISION)
        self.assertIn("## New\n\n- Set shift times in presets (0000000)\n", notes)
        self.assertIn("## Fixed\n\n- Breaking change: print `HH:MM` for @\u200bsomeone (0000000)\n", notes)
        self.assertIn("- Explain shift times (0000000)\n- Tidy <\u200bb>rules (0000000)\n\n</details>", notes)
        self.assertNotIn("Merge", notes)
        self.assertNotIn("## Faster", notes)
        self.assertIn(f"https://github.com/owner/repository/compare/desktop-main-old...{REVISION}", notes)
        for name in publisher.INSTALLERS:
            self.assertIn(f"`{name}`", notes)

    def test_notes_start_from_the_nearest_earlier_release_of_the_same_kind(self):
        self.add_previous_release("desktop-main-newer", "behind")
        self.add_previous_release("desktop-main-far", "ahead", ["fix: far", "fix: near"])
        self.add_previous_release("desktop-main-near", "ahead", ["fix: near"])
        self.add_previous_release("frontdesk-v0.2.0", "ahead", ["feat: stable"] * 3)
        notes = publisher.release_notes(self.api, REVISION)
        self.assertIn("Near", notes)
        self.assertNotIn("Far", notes)
        self.assertIn("compare/frontdesk-v0.2.0...", publisher.release_notes(self.api, REVISION, "frontdesk-v"))

    def test_notes_say_when_the_app_did_not_change_or_the_list_is_cut(self):
        self.add_previous_release("desktop-main-old", "ahead", ["ci: retry runners"], total=251)
        notes = publisher.release_notes(self.api, REVISION)
        self.assertIn("no new features or fixes", notes)
        self.assertIn("250 more commits", notes)

    def test_first_release_describes_only_its_downloads(self):
        self.assertTrue(publisher.release_notes(self.api, REVISION).startswith("## Downloads"))

    def test_published_release_carries_its_notes(self):
        self.add_previous_release("desktop-main-old", "ahead", ["fix: print shift times"])
        publisher.publish(self.api, REVISION, self.assets, version=VERSION)
        self.assertEqual(self.api.release["body"], publisher.release_notes(self.api, REVISION))
        self.assertIn("Print shift times", self.api.release["body"])

    def test_publish_uses_a_draft_until_every_remote_digest_matches(self):
        publisher.publish(self.api, REVISION, self.assets, version=VERSION)
        self.assertEqual(len(self.api.assets), 16)
        self.assertEqual(self.api.calls[0][1], "git/refs")
        create = self.api.calls[1]
        self.assertEqual(create[1], "releases")
        self.assertEqual(create[2]["name"], "FrontDesk v1.2.3")
        self.assertTrue(create[2]["draft"])
        self.assertFalse(create[2]["prerelease"])
        self.assertEqual(create[2]["make_latest"], "false")
        self.assertEqual(self.api.calls[-1][0], "patch")
        self.assertFalse(self.api.release["draft"])
        self.assertEqual(self.api.release["make_latest"], "true")
        self.assertEqual(self.api.latest["tag_name"], TAG)

    def test_out_of_order_build_does_not_replace_a_newer_latest_release(self):
        latest_tag = f"desktop-main-{'b' * 40}"
        self.api.latest = {"tag_name": latest_tag}
        self.api.compare_status = "behind"
        publisher.publish(self.api, REVISION, self.assets, version=VERSION)
        self.assertFalse(self.api.release["draft"])
        self.assertEqual(self.api.release["make_latest"], "false")
        self.assertEqual(self.api.latest["tag_name"], latest_tag)

    def test_newer_commit_replaces_the_previous_latest_release(self):
        self.api.latest = {"tag_name": f"desktop-main-{'b' * 40}"}
        self.api.compare_status = "ahead"
        publisher.publish(self.api, REVISION, self.assets, version=VERSION)
        self.assertEqual(self.api.latest["tag_name"], TAG)

    def test_rerun_never_overwrites_a_published_asset(self):
        publisher.publish(self.api, REVISION, self.assets, version=VERSION)
        self.api.calls.clear()
        publisher.publish(self.api, REVISION, self.assets, version=VERSION)
        self.assertEqual(self.api.calls, [])
        self.api.assets[0]["digest"] = f"sha256:{'0' * 64}"
        with self.assertRaisesRegex(RuntimeError, "digest differs"):
            publisher.publish(self.api, REVISION, self.assets, version=VERSION)
        self.assertEqual(self.api.calls, [])

    def test_draft_resumes_only_missing_verified_assets(self):
        publisher.publish(self.api, REVISION, self.assets, version=VERSION)
        self.api.release["draft"] = True
        self.api.release["name"] = f"FrontDesk main {REVISION}"
        self.api.assets = self.api.assets[:4]
        self.api.calls.clear()
        publisher.publish(self.api, REVISION, self.assets, version=VERSION)
        self.assertEqual(sum(call[0] == "upload" for call in self.api.calls), 12)
        self.assertEqual(self.api.release["name"], "FrontDesk v1.2.3")
        self.assertFalse(self.api.release["draft"])

    def test_failed_upload_never_publishes_the_draft(self):
        self.api.fail_upload = True
        with self.assertRaisesRegex(RuntimeError, "upload failed"):
            publisher.publish(self.api, REVISION, self.assets, version=VERSION)
        self.assertTrue(self.api.release["draft"])
        self.assertFalse(any(call[0] == "patch" for call in self.api.calls))

    def test_failed_rust_workflow_never_creates_a_tag_or_release(self):
        self.api.runs[0]["conclusion"] = "failure"
        with self.assertRaisesRegex(RuntimeError, "Rust workflow did not pass"):
            publisher.publish(self.api, REVISION, self.assets, version=VERSION)
        self.assertEqual(self.api.calls, [])

    def test_waits_for_matching_main_push_and_ignores_other_runs(self):
        other = {"head_sha": "f" * 40, "head_branch": "main", "event": "push",
                 "status": "completed", "conclusion": "success"}
        matching = dict(self.api.runs[0])
        with patch.object(self.api, "get", side_effect=[
            {"workflow_runs": [other]},
            {"workflow_runs": [matching]},
        ]), patch.object(publisher.time, "sleep") as sleep:
            publisher.wait_for_rust_verification(self.api, REVISION)
        sleep.assert_called_once_with(10)

    def test_wrong_tag_or_unexpected_asset_stops_publication(self):
        self.api.ref = {"object": {"type": "commit", "sha": "f" * 40}}
        with self.assertRaisesRegex(RuntimeError, "does not point"):
            publisher.publish(self.api, REVISION, self.assets, version=VERSION)
        self.assertEqual(self.api.calls, [])
        self.api.ref = {"object": {"type": "commit", "sha": REVISION}}
        self.api.release = {"id": 123, "tag_name": TAG, "draft": True, "prerelease": False}
        self.api.assets = [{"name": "surprise.exe"}]
        with self.assertRaisesRegex(RuntimeError, "unexpected"):
            publisher.publish(self.api, REVISION, self.assets, version=VERSION)
        self.assertEqual(self.api.calls, [])

    def test_rejects_missing_tampered_or_misnamed_checksums(self):
        checksum = self.directory / f"{publisher.INSTALLERS[0]}.sha256"
        checksum.write_text(f"{'0' * 64}  wrong-name.deb\n", encoding="ascii")
        with self.assertRaisesRegex(RuntimeError, "Checksum does not match"):
            publisher.validate_assets(self.directory)
        checksum.unlink()
        with self.assertRaisesRegex(RuntimeError, "Missing regular"):
            publisher.validate_assets(self.directory)

    def test_rejects_tampered_legacy_binaries(self):
        (self.legacy_directory / publisher.LEGACY_BINARIES[0]).write_bytes(b"changed")
        with self.assertRaisesRegex(RuntimeError, "Legacy tm checksums do not match"):
            publisher.validate_legacy_assets(self.legacy_directory)

    def test_streams_asset_with_declared_length(self):
        asset = self.directory / publisher.INSTALLERS[0]
        api = publisher.GitHub("owner/repository", "test-token")
        with patch.object(publisher.request, "urlopen", return_value=io.BytesIO(b"{}")) as urlopen:
            api.upload(123, asset)
        req = urlopen.call_args.args[0]
        self.assertEqual(req.get_header("Content-length"), str(asset.stat().st_size))
        self.assertEqual(req.get_header("Content-type"), "application/octet-stream")
        self.assertIn(f"name={asset.name}", req.full_url)


if __name__ == "__main__":
    unittest.main()
