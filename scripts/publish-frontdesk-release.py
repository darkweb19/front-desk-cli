#!/usr/bin/env python3
"""Publish verified installers for a main commit and promote the newest build."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import sys
import time
import tomllib
from urllib import error, parse, request


INSTALLERS = (
    "frontdesk-x86_64-unknown-linux-gnu.deb",
    "frontdesk-aarch64-unknown-linux-gnu.deb",
    "frontdesk-x86_64-apple-darwin.dmg",
    "frontdesk-aarch64-apple-darwin.dmg",
    "frontdesk-x86_64-pc-windows-msvc-setup.exe",
)
DOWNLOADS = (
    ("Windows (x86-64)", "frontdesk-x86_64-pc-windows-msvc-setup.exe"),
    ("Mac with Apple silicon", "frontdesk-aarch64-apple-darwin.dmg"),
    ("Mac with Intel", "frontdesk-x86_64-apple-darwin.dmg"),
    ("Linux (x86-64)", "frontdesk-x86_64-unknown-linux-gnu.deb"),
    ("Linux (ARM64)", "frontdesk-aarch64-unknown-linux-gnu.deb"),
)
# Conventional commit types that change the app for the people who use it.
NOTE_SECTIONS = (("feat", "New"), ("fix", "Fixed"), ("perf", "Faster"))
COMMIT_SUBJECT = re.compile(r"([a-z]+)(?:\([^)]*\))?(!)?: +(.+)")
LEGACY_BINARIES = (
    "tm_darwin_amd64",
    "tm_darwin_arm64",
    "tm_linux_amd64",
    "tm_linux_arm64",
    "tm_windows_amd64.exe",
)


def file_digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def release_asset(path):
    if not path.is_file() or path.is_symlink():
        raise RuntimeError(f"Missing regular release asset: {path.name}")
    size = path.stat().st_size
    if size == 0:
        raise RuntimeError(f"Release asset is empty: {path.name}.")
    return path, size, file_digest(path)


def validate_assets(directory):
    """Require the five installers and a matching checksum for each."""
    assets = {}
    for name in INSTALLERS:
        installer = directory / name
        checksum = directory / f"{name}.sha256"
        assets[name] = release_asset(installer)
        assets[checksum.name] = release_asset(checksum)
        digest = assets[name][2]
        if assets[checksum.name][1] > 1024 or checksum.read_bytes() != f"{digest}  {name}\n".encode("ascii"):
            raise RuntimeError(f"Checksum does not match {name}.")
    return assets


def validate_legacy_assets(directory):
    assets = {name: release_asset(directory / name) for name in LEGACY_BINARIES}
    checksums = directory / "SHA256SUMS"
    assets[checksums.name] = release_asset(checksums)
    expected = "".join(f"{assets[name][2]}  {name}\n" for name in LEGACY_BINARIES)
    if assets[checksums.name][1] != len(expected) or checksums.read_bytes() != expected.encode("ascii"):
        raise RuntimeError("Legacy tm checksums do not match the release binaries.")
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
    if (release.get("tag_name") != tag or release.get("prerelease") is not False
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


def should_promote(api, revision):
    latest = api.get("releases/latest", allow_missing=True)
    match = re.fullmatch(r"desktop-main-([0-9a-f]{40})", (latest or {}).get("tag_name", ""))
    if not match:
        return True
    previous = match.group(1)
    if previous == revision:
        return False
    status = api.get(f"compare/{previous}...{revision}").get("status")
    if status not in {"ahead", "behind"}:
        raise RuntimeError("The candidate and Latest release commits are not on the same main history.")
    # Package runs can finish out of order. Compare the commits under the
    # publication job's shared concurrency group before changing Latest.
    return status == "ahead"


def next_release_title(api, version):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("The FrontDesk package version must be in X.Y.Z format.")
    next_version = tuple(map(int, version.split(".")))
    page = 1
    while True:
        releases = api.get(f"releases?per_page=100&page={page}")
        for release in releases:
            if release["draft"] or not release["tag_name"].startswith(("desktop-main-", "frontdesk-v")):
                continue
            match = re.fullmatch(r"FrontDesk v?([0-9]+)\.([0-9]+)\.([0-9]+)", release.get("name") or "")
            if match:
                major, minor, patch = map(int, match.groups())
                next_version = max(next_version, (major, minor, patch + 1))
        if len(releases) < 100:
            break
        page += 1
    major, minor, patch = next_version
    return f"FrontDesk v{major}.{minor}.{patch}"


def changes_since_previous_release(api, revision, prefix):
    """Return the nearest earlier release's tag and the comparison from it."""
    nearest = None
    # Builds can publish out of order, so the newest release is not always the
    # one before this commit. Ten recent releases cover that without paging.
    releases = [release for release in api.get("releases?per_page=100&page=1")
                if not release["draft"] and release["tag_name"].startswith(prefix)]
    for release in releases[:10]:
        comparison = api.get(f"compare/{release['tag_name']}...{revision}")
        if comparison["status"] == "ahead" and (
                nearest is None or comparison["ahead_by"] < nearest[1]["ahead_by"]):
            nearest = release["tag_name"], comparison
    return nearest


def note_line(sha, text):
    # A zero-width space stops commit text from mentioning GitHub users or
    # starting an HTML tag.
    text = re.sub(r"([@<])(?=[\w/!])", "\\1\u200b", text)
    return f"- {text[:1].upper()}{text[1:]} ({sha[:7]})"


def release_notes(api, revision, prefix="desktop-main-"):
    """Describe the changes since the previous release from the commit subjects."""
    sections = {kind: [] for kind, _ in NOTE_SECTIONS}
    other = []
    previous = changes_since_previous_release(api, revision, prefix)
    lines = []
    if previous:
        tag, comparison = previous
        for commit in comparison["commits"]:
            if len(commit["parents"]) > 1:
                continue
            subject = commit["commit"]["message"].splitlines()[0]
            match = COMMIT_SUBJECT.fullmatch(subject)
            kind, breaking, text = match.groups() if match else (None, None, subject)
            line = note_line(commit["sha"], f"Breaking change: {text}" if breaking else text)
            sections.get(kind, other).append(line)
        for kind, heading in NOTE_SECTIONS:
            if sections[kind]:
                lines += [f"## {heading}", "", *sections[kind], ""]
        if not lines:
            lines += ["This build has no new features or fixes in the app.", ""]
        if other:
            lines += ["<details>", "<summary>Other changes (docs, tests and build)</summary>", "",
                      *other, "", "</details>", ""]
        # GitHub lists at most 250 commits in one comparison.
        missing = comparison["total_commits"] - len(comparison["commits"])
        if missing > 0:
            lines += [f"{missing} more commits are in the full list.", ""]
        url = f"https://github.com/{api.repository}/compare/{tag}...{revision}"
        lines += [f"[See every change since the previous release]({url})", ""]
    lines += ["## Downloads", "", "| Computer | File |", "| --- | --- |",
              *(f"| {computer} | `{name}` |" for computer, name in DOWNLOADS), "",
              "Each installer has a matching `.sha256` file to check the download. "
              "The `tm` files are for the older command-line app.", "",
              f"Built from commit {revision} after all checks passed."]
    return "\n".join(lines) + "\n"


def publish(api, revision, assets, *, version, verify_push=True):
    tag = f"desktop-main-{revision}"
    title = f"FrontDesk v{version}"
    if verify_push:
        wait_for_rust_verification(api, revision)
    ensure_tag(api, tag, revision)
    release = api.get(f"releases/tags/{tag}", allow_missing=True)
    if release is None:
        release = api.post("releases", {
            "tag_name": tag,
            "target_commitish": revision,
            "name": title,
            "body": f"Unfinished FrontDesk release for commit `{revision}`.",
            "draft": True,
            "prerelease": False,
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
    promote = should_promote(api, revision)
    if release["draft"] or promote:
        changes = {
            "draft": False, "prerelease": False,
            "make_latest": "true" if promote else "false",
        }
        if release["draft"]:
            changes["name"] = next_release_title(api, version)
            changes["body"] = release_notes(api, revision)
        release = api.patch(f"releases/{release_id}", changes)
        verify_release(release, tag)
        if release["draft"]:
            raise RuntimeError("GitHub did not publish the completed release.")
    print(f"Verified release {tag} with {len(assets)} assets." + (" Promoted to Latest." if promote else ""))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path, help="Directory containing all matrix artifacts")
    parser.add_argument("--legacy-assets", type=Path, help="Directory containing the original tm release files")
    parser.add_argument("--next-title", action="store_true", help="Print the next FrontDesk release title")
    parser.add_argument("--notes-since", metavar="TAG_PREFIX",
                        help="Print notes for the revision since the last release whose tag has this prefix")
    args = parser.parse_args()
    if not args.next_title and not args.notes_since and (args.assets is None or args.legacy_assets is None):
        parser.error("--assets and --legacy-assets are required when publishing installers")
    revision = os.environ.get("FRONTDESK_BUILD_REVISION", "")
    repository = os.environ.get("GITHUB_REPOSITORY", "")
    token = os.environ.get("GITHUB_TOKEN", "")
    try:
        if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository):
            raise RuntimeError("GITHUB_REPOSITORY must be an owner/repository name.")
        if not token:
            raise RuntimeError("GITHUB_TOKEN is required to publish the release.")
        manifest_path = Path(__file__).resolve().parents[1] / "Cargo.toml"
        with manifest_path.open("rb") as manifest:
            version = tomllib.load(manifest)["workspace"]["package"]["version"]
        api = GitHub(repository, token)
        if args.next_title:
            print(next_release_title(api, version))
            return 0
        if not re.fullmatch(r"[0-9a-f]{40}", revision):
            raise RuntimeError("FRONTDESK_BUILD_REVISION must be a full lowercase Git commit SHA.")
        if args.notes_since:
            sys.stdout.reconfigure(encoding="utf-8")
            print(release_notes(api, revision, args.notes_since), end="")
            return 0
        assets = validate_assets(args.assets)
        assets.update(validate_legacy_assets(args.legacy_assets))
        # Manual publication has already passed the reusable Rust workflow
        # required by its publish job. Push verification runs separately.
        publish(
            api, revision, assets, version=version,
            verify_push=os.environ.get("GITHUB_EVENT_NAME") != "workflow_dispatch",
        )
    except (OSError, RuntimeError, ValueError) as exc:
        print(f"FrontDesk release failed: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
