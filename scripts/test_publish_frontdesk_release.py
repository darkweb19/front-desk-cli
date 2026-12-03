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


class FakeGitHub:
    def __init__(self):
        self.ref = None
        self.release = None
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
            (self.directory / f"{name}.sha256").write_text(f"{digest}  {name}\n", encoding="ascii")
        self.assets = publisher.validate_assets(self.directory)
        self.api = FakeGitHub()

    def test_release_names_match_every_packager_target(self):
        self.assertEqual(set(publisher.INSTALLERS),
                         {packager.native_installer_name(target) for target in packager.TARGETS})

    def test_publish_uses_a_draft_until_every_remote_digest_matches(self):
        publisher.publish(self.api, REVISION, self.assets)
        self.assertEqual(len(self.api.assets), 10)
        self.assertEqual(self.api.calls[0][1], "git/refs")
        create = self.api.calls[1]
        self.assertEqual(create[1], "releases")
        self.assertTrue(create[2]["draft"])
        self.assertTrue(create[2]["prerelease"])
        self.assertEqual(create[2]["make_latest"], "false")
        self.assertEqual(self.api.calls[-1][0], "patch")
        self.assertFalse(self.api.release["draft"])
        self.assertEqual(self.api.release["make_latest"], "false")

    def test_rerun_never_overwrites_a_published_asset(self):
        publisher.publish(self.api, REVISION, self.assets)
        self.api.calls.clear()
        publisher.publish(self.api, REVISION, self.assets)
        self.assertEqual(self.api.calls, [])
        self.api.assets[0]["digest"] = f"sha256:{'0' * 64}"
        with self.assertRaisesRegex(RuntimeError, "digest differs"):
            publisher.publish(self.api, REVISION, self.assets)
        self.assertEqual(self.api.calls, [])

    def test_draft_resumes_only_missing_verified_assets(self):
        publisher.publish(self.api, REVISION, self.assets)
        self.api.release["draft"] = True
        self.api.assets = self.api.assets[:4]
        self.api.calls.clear()
        publisher.publish(self.api, REVISION, self.assets)
        self.assertEqual(sum(call[0] == "upload" for call in self.api.calls), 6)
        self.assertFalse(self.api.release["draft"])

    def test_failed_upload_never_publishes_the_draft(self):
        self.api.fail_upload = True
        with self.assertRaisesRegex(RuntimeError, "upload failed"):
            publisher.publish(self.api, REVISION, self.assets)
        self.assertTrue(self.api.release["draft"])
        self.assertFalse(any(call[0] == "patch" for call in self.api.calls))

    def test_failed_rust_workflow_never_creates_a_tag_or_release(self):
        self.api.runs[0]["conclusion"] = "failure"
        with self.assertRaisesRegex(RuntimeError, "Rust workflow did not pass"):
            publisher.publish(self.api, REVISION, self.assets)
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
            publisher.publish(self.api, REVISION, self.assets)
        self.assertEqual(self.api.calls, [])
        self.api.ref = {"object": {"type": "commit", "sha": REVISION}}
        self.api.release = {"id": 123, "tag_name": TAG, "draft": True, "prerelease": True}
        self.api.assets = [{"name": "surprise.exe"}]
        with self.assertRaisesRegex(RuntimeError, "unexpected"):
            publisher.publish(self.api, REVISION, self.assets)
        self.assertEqual(self.api.calls, [])

    def test_rejects_missing_tampered_or_misnamed_checksums(self):
        checksum = self.directory / f"{publisher.INSTALLERS[0]}.sha256"
        checksum.write_text(f"{'0' * 64}  wrong-name.deb\n", encoding="ascii")
        with self.assertRaisesRegex(RuntimeError, "Checksum does not match"):
            publisher.validate_assets(self.directory)
        checksum.unlink()
        with self.assertRaisesRegex(RuntimeError, "Missing regular"):
            publisher.validate_assets(self.directory)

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
