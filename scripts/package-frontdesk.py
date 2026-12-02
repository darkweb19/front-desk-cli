#!/usr/bin/env python3
"""Build and verify a native FrontDesk package and its SHA-256 checksum."""

import argparse
from dataclasses import dataclass
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import plistlib
import re
import stat
import subprocess
import sys
import tarfile
import tempfile
from xml.etree import ElementTree
import zipfile

REPO = Path(__file__).resolve().parents[1]
TARGETS = {
    "x86_64-unknown-linux-gnu": "linux",
    "aarch64-unknown-linux-gnu": "linux",
    "x86_64-apple-darwin": "macos",
    "aarch64-apple-darwin": "macos",
    "x86_64-pc-windows-msvc": "windows",
}
CLI = "frontdesk-cli"
DESKTOP = "frontdesk-desktop"
SAMPLE_ACTIVITY = "Inspected the service entrance"
SAMPLE_NOTE = "Leave the spare keys at the desk"
SAMPLE_REPORT = "202608152"


@dataclass(frozen=True)
class Member:
    name: str
    data: bytes
    executable: bool = False

    @property
    def mode(self):
        return 0o755 if self.executable else 0o644


def capture(args, cwd=REPO, env=None):
    result = subprocess.run(
        args, cwd=cwd, env=env, capture_output=True, text=True,
        encoding="utf-8", errors="replace", timeout=150,
    )
    if result.returncode:
        details = result.stderr.strip() or result.stdout.strip()
        raise RuntimeError(f"{Path(args[0]).name} exited with {result.returncode}. {details}")
    return result.stdout.strip()


def native_target(expected):
    host = re.search(r"^host: (\S+)$", capture(["rustc", "-vV"]), re.MULTILINE)
    if not host or host[1] not in TARGETS:
        raise RuntimeError("Use a supported native Rust toolchain. See --help.")
    if expected and expected != host[1]:
        raise RuntimeError(f"The requested target is {expected}. This toolchain is {host[1]}.")
    return host[1]


def package_version(metadata):
    versions = {
        package["name"]: package["version"] for package in metadata["packages"]
        if package["name"] in (CLI, DESKTOP)
    }
    if versions.keys() != {CLI, DESKTOP} or versions[CLI] != versions[DESKTOP]:
        raise RuntimeError("The CLI and desktop packages must have the same version.")
    return versions[CLI]


def bundle_members(binaries, platform, version, name):
    extension = ".exe" if platform == "windows" else ""
    cli = f"{CLI}{extension}"
    desktop = (
        f"FrontDesk.app/Contents/MacOS/{DESKTOP}"
        if platform == "macos" else f"{DESKTOP}{extension}"
    )
    members = [
        Member(f"{name}/{cli}", (binaries / cli).read_bytes(), True),
        Member(f"{name}/{desktop}", (binaries / f"{DESKTOP}{extension}").read_bytes(), True),
        Member(f"{name}/README.md", (REPO / "docs/frontdesk-distribution.md").read_bytes()),
    ]
    if platform == "macos":
        info = plistlib.dumps({
            "CFBundleExecutable": DESKTOP,
            "CFBundleIdentifier": "io.github.darkweb19.frontdesk",
            "CFBundleName": "FrontDesk",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": version.split("-", 1)[0].split("+", 1)[0],
            "CFBundleVersion": version.split("-", 1)[0].split("+", 1)[0],
        })
        members.append(Member(f"{name}/FrontDesk.app/Contents/Info.plist", info))
    return sorted(members, key=lambda member: member.name), cli, desktop


def write_archive(path, members, platform):
    if platform == "linux":
        with path.open("wb") as output:
            with gzip.GzipFile(filename="", mode="wb", fileobj=output, mtime=0) as compressed:
                with tarfile.open(fileobj=compressed, mode="w") as archive:
                    for member in members:
                        info = tarfile.TarInfo(member.name)
                        info.size = len(member.data)
                        info.mode = member.mode
                        archive.addfile(info, io.BytesIO(member.data))
    else:
        with zipfile.ZipFile(path, "w") as archive:
            for member in members:
                info = zipfile.ZipInfo(member.name)
                info.create_system = 3
                info.external_attr = (stat.S_IFREG | member.mode) << 16
                archive.writestr(info, member.data, compress_type=zipfile.ZIP_DEFLATED)


def unpack_archive(path, output, members, platform):
    expected = {member.name: member.mode for member in members}
    if platform == "linux":
        with tarfile.open(path) as archive:
            actual = {member.name: member.mode for member in archive if member.isfile()}
            if actual != expected:
                raise RuntimeError("Package file paths or modes differ from the manifest.")
            archive.extractall(output, filter="data")
    else:
        with zipfile.ZipFile(path) as archive:
            actual = {entry.filename: (entry.external_attr >> 16) & 0o777
                      for entry in archive.infolist()}
            if actual != expected:
                raise RuntimeError("Package file paths or modes differ from the manifest.")
            archive.extractall(output)
            if platform == "macos":
                # Restore the Unix modes carried in the ZIP, as unzip does.
                for name, mode in actual.items():
                    (output / name).chmod(mode)


def verify_package(package, cli_path, desktop_path, version, work, check_pdf):
    data = work / "data"
    report_dir = work / "reports"
    report_dir.mkdir()
    cache = work / "cache"
    cache.mkdir()
    env = dict(os.environ, FRONTDESK_DATA_DIR=str(data), XDG_CACHE_HOME=str(cache))
    cli = package / cli_path
    desktop = package / desktop_path
    for binary, name in ((cli, CLI), (desktop, DESKTOP)):
        if capture([binary, "--version"], cwd=work, env=env) != f"{name} {version}":
            raise RuntimeError(f"The packaged {name} does not match version {version}.")

    capture([cli, "--shift", "2026-08-15", "2"], cwd=work, env=env)
    capture([cli, "--add-at", "18:30", SAMPLE_ACTIVITY], cwd=work, env=env)
    capture([cli, "--note", SAMPLE_NOTE], cwd=work, env=env)
    capture([cli, "--generate", report_dir], cwd=work, env=env)
    report = report_dir / f"{SAMPLE_REPORT}.docx"
    with zipfile.ZipFile(report) as document:
        if document.testzip() is not None:
            raise RuntimeError("The packaged CLI generated a corrupt Word archive.")
        text = "".join(ElementTree.fromstring(document.read("word/document.xml")).itertext())
        require_text(text, "Word", "2026-08-15", SAMPLE_ACTIVITY, SAMPLE_NOTE)
    captured = capture([cli, "--list"], cwd=work, env=env)
    require_text(captured, "shift log", SAMPLE_ACTIVITY)

    if check_pdf:
        capture([cli, "--generate-pdf", report_dir], cwd=work, env=env)
        pdf = report_dir / f"{SAMPLE_REPORT}.pdf"
        require_text(pdf_text(pdf, work, env), "PDF", SAMPLE_ACTIVITY, SAMPLE_NOTE)
        verify_publication(cli, report, work, env)


def verify_publication(cli, report, work, env):
    reports = work / "daily"
    archive = work / "archive"
    reports.mkdir()
    original = report.read_bytes()
    capture([cli, "--publish-word", report, reports, archive], cwd=work, env=env)
    published = reports / "2026 Shift Reports" / "SHIFT REPORT - AUGUST 2026" / f"{SAMPLE_REPORT}.pdf"
    require_text(pdf_text(published, work, env), "published PDF", SAMPLE_ACTIVITY, SAMPLE_NOTE)
    archived = archive / "202608" / report.name
    if archived.read_bytes() != original or report.read_bytes() != original:
        raise RuntimeError("Publication changed the original Word report or its archived copy.")


def pdf_text(path, work, env):
    if sys.platform == "darwin":
        script = """
import Foundation
import PDFKit

guard let path = ProcessInfo.processInfo.environment["FRONTDESK_VERIFY_PDF"],
      let text = PDFDocument(url: URL(fileURLWithPath: path))?.string else {
    FileHandle.standardError.write(Data("Could not read text from the PDF.".utf8))
    exit(1)
}
print(text)
"""
        args = ["swift", "-e", script]
        env = dict(env, FRONTDESK_VERIFY_PDF=str(path))
    else:
        args = ["pdftotext", "-enc", "UTF-8", path, "-"]
    return " ".join(capture(args, cwd=work, env=env).split())


def require_text(text, artifact, *expected):
    for phrase in expected:
        if phrase not in text:
            raise RuntimeError(f"The {artifact} is missing {phrase!r}.")


def package(args):
    target = native_target(args.target)
    platform = TARGETS[target]
    metadata = json.loads(capture(["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]))
    version = package_version(metadata)
    target_dir = Path(metadata["target_directory"])
    subprocess.run(
        ["cargo", "build", "--locked", "--release", "--workspace", "--target", target],
        cwd=REPO, check=True,
    )

    output = args.output_dir.resolve() if args.output_dir else target_dir / "dist"
    output.mkdir(parents=True, exist_ok=True)
    name = f"frontdesk-{version}-{target}"
    suffix = ".tar.gz" if platform == "linux" else ".zip"
    archive_name = name + suffix
    members, cli, desktop = bundle_members(target_dir / target / "release", platform, version, name)

    with tempfile.TemporaryDirectory(prefix=".frontdesk-package-", dir=output) as folder:
        stage = Path(folder)
        archive = stage / archive_name
        write_archive(archive, members, platform)
        extracted = stage / "unpacked"
        unpack_archive(archive, extracted, members, platform)
        verify_package(extracted / name, cli, desktop, version, stage, args.check_pdf)
        with archive.open("rb") as file:
            digest = hashlib.file_digest(file, "sha256").hexdigest()
        checksum = stage / f"{archive_name}.sha256"
        checksum.write_bytes(f"{digest}  {archive_name}\n".encode("ascii"))
        archive.replace(output / archive.name)
        checksum.replace(output / checksum.name)

    print(f"Verified {output / archive_name}")
    print(f"SHA-256 {digest}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=TARGETS, help="Expected native target for this toolchain")
    parser.add_argument("--output-dir", type=Path, help="Defaults to dist in the Cargo target directory")
    parser.add_argument("--check-pdf", action="store_true", help="Verify PDF export and publishing with LibreOffice")
    args = parser.parse_args()
    try:
        package(args)
    except (OSError, RuntimeError, subprocess.SubprocessError, zipfile.BadZipFile, ElementTree.ParseError) as error:
        print(f"FrontDesk packaging failed. {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
