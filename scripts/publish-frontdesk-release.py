#!/usr/bin/env python3
"""Publish an immutable, checksum-verified prerelease for one main commit."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import sys
import time
from urllib import error, parse, request


INSTALLERS = (
    "frontdesk-x86_64-unknown-linux-gnu.deb",
    "frontdesk-aarch64-unknown-linux-gnu.deb",
    "frontdesk-x86_64-apple-darwin.dmg",
    "frontdesk-aarch64-apple-darwin.dmg",
    "frontdesk-x86_64-pc-windows-msvc-setup.exe",
)


def file_digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def validate_assets(directory):
    """Require the five installers and a matching checksum for each."""
    assets = {}
    for name in INSTALLERS:
        installer = directory / name
        checksum = directory / f"{name}.sha256"
        for path in (installer, checksum):
            if not path.is_file() or path.is_symlink():
                raise RuntimeError(f"Missing regular release asset: {path.name}")
        if installer.stat().st_size == 0:
            raise RuntimeError(f"Release installer is empty: {name}.")
        digest = file_digest(installer)
        if checksum.stat().st_size > 1024 or checksum.read_bytes() != f"{digest}  {name}\n".encode("ascii"):
            raise RuntimeError(f"Checksum does not match {name}.")
        assets[name] = (installer, installer.stat().st_size, digest)
        assets[checksum.name] = (checksum, checksum.stat().st_size, file_digest(checksum))
    return assets


class GitHub:
    def __init__(self, repository, token):
        self.repository = repository
        self.headers = {
            "Accept": "application/vnd.github+json",
            "Authorization": f"Bearer {token}",
            "User-Agent": "frontdesk-release-publisher",
            "X-GitHub-Api-Version": "2022-11-28",
        }

    def send(self, method, url, data=None, headers=None, allow_missing=False):
        req = request.Request(url, data=data, method=method, headers=dict(self.headers, **(headers or {})))
        try:
            with request.urlopen(req, timeout=600) as response:
                return json.load(response)
        except error.HTTPError as exc:
            if allow_missing and exc.code == 404:
                return None
            raise RuntimeError(f"GitHub {method} failed with HTTP {exc.code} for {url}.") from exc
        except error.URLError as exc:
            raise RuntimeError(f"GitHub {method} could not connect: {exc.reason}.") from exc

    def get(self, path, allow_missing=False):
        return self.send("GET", f"https://api.github.com/repos/{self.repository}/{path}",
                         allow_missing=allow_missing)

    def post(self, path, payload):
        return self.send("POST", f"https://api.github.com/repos/{self.repository}/{path}",
                         json.dumps(payload).encode("utf-8"), {"Content-Type": "application/json"})

    def patch(self, path, payload):
        return self.send("PATCH", f"https://api.github.com/repos/{self.repository}/{path}",
                         json.dumps(payload).encode("utf-8"), {"Content-Type": "application/json"})

    def upload(self, release_id, path):
        query = parse.urlencode({"name": path.name})
        url = f"https://uploads.github.com/repos/{self.repository}/releases/{release_id}/assets?{query}"
        with path.open("rb") as source:
            return self.send("POST", url, source, {
                "Content-Type": "application/octet-stream",
                "Content-Length": str(path.stat().st_size),
            })


def ensure_tag(api, tag, revision):
    ref = api.get(f"git/ref/tags/{tag}", allow_missing=True)
    if ref is None:
        api.post("git/refs", {"ref": f"refs/tags/{tag}", "sha": revision})
        ref = api.get(f"git/ref/tags/{tag}")
    verify_tag(ref, tag, revision)


def verify_tag(ref, tag, revision):
    obj = ref.get("object", {})
    if obj.get("type") != "commit" or obj.get("sha") != revision:
        raise RuntimeError(f"Tag {tag} does not point directly to commit {revision}.")


def verify_release(release, tag):
    if (release.get("tag_name") != tag or release.get("prerelease") is not True
            or not isinstance(release.get("draft"), bool) or not isinstance(release.get("id"), int)):
        raise RuntimeError(f"Existing release {tag} has unexpected metadata.")


def inspect_remote_assets(api, release_id, assets, require_all):
    remote = api.get(f"releases/{release_id}/assets?per_page=100")
    if not isinstance(remote, list) or len(remote) > len(assets):
        raise RuntimeError("Release has unexpected assets.")
    found = set()
    pending = False
    for item in remote:
        name = item.get("name")
        if name not in assets or name in found:
            raise RuntimeError(f"Release has an unexpected or duplicate asset: {name}.")
        found.add(name)
        _, size, digest = assets[name]
        if item.get("state") != "uploaded" or item.get("size") != size:
            raise RuntimeError(f"Remote asset is incomplete or has the wrong size: {name}.")
        if item.get("digest") is None:
            pending = True
        elif item["digest"] != f"sha256:{digest}":
            raise RuntimeError(f"Remote asset digest differs from the verified local file: {name}.")
    if require_all and found != set(assets):
        raise RuntimeError("Release is missing one or more required assets.")
    return found, pending


def wait_for_remote_assets(api, release_id, assets):
    for attempt in range(15):
        _, pending = inspect_remote_assets(api, release_id, assets, require_all=True)
        if not pending:
            return
        if attempt < 14:
            time.sleep(2)
    raise RuntimeError("GitHub did not provide all release asset digests in time.")


def wait_for_rust_verification(api, revision):
    query = parse.urlencode({
        "head_sha": revision, "branch": "main", "event": "push", "per_page": 100,
    })
    path = f"actions/workflows/frontdesk-rust.yml/runs?{query}"
    for attempt in range(60):
        result = api.get(path)
        runs = [run for run in result.get("workflow_runs", [])
                if run.get("head_sha") == revision and run.get("head_branch") == "main"
                and run.get("event") == "push"]
        if any(run.get("status") == "completed" and run.get("conclusion") == "success" for run in runs):
            return
        if runs and all(run.get("status") == "completed" for run in runs):
            raise RuntimeError("The FrontDesk Rust workflow did not pass for this main commit.")
        if attempt < 59:
            time.sleep(10)
    raise RuntimeError("Timed out waiting for FrontDesk Rust verification of this main commit.")


def publish(api, revision, assets):
    tag = f"desktop-main-{revision}"
    wait_for_rust_verification(api, revision)
    ensure_tag(api, tag, revision)
    release = api.get(f"releases/tags/{tag}", allow_missing=True)
    if release is None:
        release = api.post("releases", {
            "tag_name": tag,
            "target_commitish": revision,
            "name": f"FrontDesk main {revision}",
            "body": f"Automated FrontDesk installers for commit `{revision}`.",
            "draft": True,
            "prerelease": True,
            "make_latest": "false",
        })
    verify_release(release, tag)
    release_id = release["id"]
    found, _ = inspect_remote_assets(api, release_id, assets, require_all=not release["draft"])
    if release["draft"]:
        for name in sorted(set(assets) - found):
            api.upload(release_id, assets[name][0])
        wait_for_remote_assets(api, release_id, assets)
        verify_tag(api.get(f"git/ref/tags/{tag}"), tag, revision)
        release = api.patch(f"releases/{release_id}", {
            "draft": False, "prerelease": True, "make_latest": "false",
        })
        verify_release(release, tag)
        if release["draft"]:
            raise RuntimeError("GitHub did not publish the completed release.")
    wait_for_remote_assets(api, release_id, assets)
    verify_tag(api.get(f"git/ref/tags/{tag}"), tag, revision)
    print(f"Verified prerelease {tag} with {len(assets)} assets.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", required=True, type=Path, help="Directory containing all matrix artifacts")
    args = parser.parse_args()
    revision = os.environ.get("FRONTDESK_BUILD_REVISION", "")
    repository = os.environ.get("GITHUB_REPOSITORY", "")
    token = os.environ.get("GITHUB_TOKEN", "")
    try:
        if not re.fullmatch(r"[0-9a-f]{40}", revision):
            raise RuntimeError("FRONTDESK_BUILD_REVISION must be a full lowercase Git commit SHA.")
        if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository):
            raise RuntimeError("GITHUB_REPOSITORY must be an owner/repository name.")
        if not token:
            raise RuntimeError("GITHUB_TOKEN is required to publish the release.")
        publish(GitHub(repository, token), revision, validate_assets(args.assets))
    except (OSError, RuntimeError, ValueError) as exc:
        print(f"FrontDesk release failed: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
