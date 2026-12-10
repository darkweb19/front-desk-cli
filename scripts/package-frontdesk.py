#!/usr/bin/env python3
"""Build and verify native FrontDesk installers and portable packages."""

import argparse
from dataclasses import dataclass
import gzip
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import plistlib
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
from xml.etree import ElementTree
import zipfile

REPO = Path(__file__).resolve().parents[1]
FRONTEND = REPO / "crates/frontdesk-desktop/frontend"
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
    data: bytes = b""
    mode: int = 0o644
    kind: str = "file"
    link_target: str = ""


def capture(args, cwd=REPO, env=None):
    result = subprocess.run(
        args, cwd=cwd, env=env, capture_output=True, text=True,
        encoding="utf-8", errors="replace", timeout=300,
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


def validate_build_revision(revision):
    if revision is None:
        return
    if not re.fullmatch(r"[0-9a-f]{40}", revision):
        raise RuntimeError("FRONTDESK_BUILD_REVISION must be a full lowercase Git commit SHA.")
    if capture(["git", "rev-parse", "HEAD"]) != revision:
        raise RuntimeError("FRONTDESK_BUILD_REVISION does not match the checked-out commit.")
    if capture(["git", "status", "--porcelain", "--untracked-files=all"]):
        raise RuntimeError("A build with FRONTDESK_BUILD_REVISION requires a clean checkout.")


def native_installer_name(target):
    suffix = {"linux": ".deb", "macos": ".dmg", "windows": "-setup.exe"}[TARGETS[target]]
    return f"frontdesk-{target}{suffix}"


def package_version(metadata):
    versions = {
        package["name"]: package["version"] for package in metadata["packages"]
        if package["name"] in (CLI, DESKTOP)
    }
    if versions.keys() != {CLI, DESKTOP} or versions[CLI] != versions[DESKTOP]:
        raise RuntimeError("The CLI and desktop packages must have the same version.")
    return versions[CLI]


def add_tree_members(source, package_name):
    if not source.is_dir():
        raise RuntimeError(f"The Tauri app bundle was not created: {source}")
    members = []
    paths = [source, *sorted(source.rglob("*"), key=lambda path: path.as_posix())]
    for path in paths:
        name = f"{package_name}/{path.relative_to(source.parent).as_posix()}"
        info = path.lstat()
        mode = stat.S_IMODE(info.st_mode)
        if stat.S_ISLNK(info.st_mode):
            target = os.readlink(path)
            members.append(Member(name, target.encode("utf-8"), mode, "symlink", target))
        elif stat.S_ISDIR(info.st_mode):
            members.append(Member(name.rstrip("/") + "/", mode=mode, kind="directory"))
        elif stat.S_ISREG(info.st_mode):
            members.append(Member(name, path.read_bytes(), mode))
        else:
            raise RuntimeError(f"Unsupported file in the Tauri app bundle: {path}")
    return members


def bundle_members(binaries, platform, version, name):
    extension = ".exe" if platform == "windows" else ""
    cli = f"{CLI}{extension}"
    members = [
        Member(f"{name}/{cli}", (binaries / cli).read_bytes(), 0o755),
        Member(f"{name}/README.md", (REPO / "docs/frontdesk-distribution.md").read_bytes()),
    ]

    if platform == "macos":
        app = binaries / "bundle/macos/FrontDesk.app"
        info_path = app / "Contents/Info.plist"
        executable = app / "Contents/MacOS" / DESKTOP
        if not executable.is_file() or not info_path.is_file():
            raise RuntimeError(f"The Tauri build did not create a complete FrontDesk.app: {app}")
        with info_path.open("rb") as file:
            info = plistlib.load(file)
        if info.get("CFBundleIdentifier") != "io.github.darkweb19.frontdesk":
            raise RuntimeError("The Tauri .app identifier does not match the published application ID.")
        if info.get("CFBundleExecutable") != DESKTOP:
            raise RuntimeError("The Tauri .app does not name the FrontDesk desktop executable.")
        members.extend(add_tree_members(app, name))
        desktop = "FrontDesk.app/Contents/MacOS/frontdesk-desktop"
    else:
        desktop = f"{DESKTOP}{extension}"
        members.append(Member(f"{name}/{desktop}", (binaries / desktop).read_bytes(), 0o755))

    return sorted(members, key=lambda member: member.name), cli, desktop


def member_type(member):
    return {
        "file": stat.S_IFREG,
        "directory": stat.S_IFDIR,
        "symlink": stat.S_IFLNK,
    }[member.kind]


def write_archive(path, members, platform):
    if platform == "linux":
        with path.open("wb") as output:
            with gzip.GzipFile(filename="", mode="wb", fileobj=output, mtime=0) as compressed:
                with tarfile.open(fileobj=compressed, mode="w") as archive:
                    for member in members:
                        info = tarfile.TarInfo(member.name)
                        info.size = len(member.data) if member.kind == "file" else 0
                        info.mode = member.mode
                        info.uid = info.gid = 0
                        info.uname = info.gname = ""
                        info.mtime = 0
                        if member.kind == "directory":
                            info.type = tarfile.DIRTYPE
                        elif member.kind == "symlink":
                            info.type = tarfile.SYMTYPE
                            info.linkname = member.link_target
                        else:
                            archive.addfile(info, io.BytesIO(member.data))
                            continue
                        archive.addfile(info)
    else:
        with zipfile.ZipFile(path, "w") as archive:
            for member in members:
                info = zipfile.ZipInfo(member.name, date_time=(1980, 1, 1, 0, 0, 0))
                info.create_system = 3
                info.external_attr = (member_type(member) | member.mode) << 16
                if member.kind == "directory":
                    info.external_attr |= 0x10
                    archive.writestr(info, b"")
                elif member.kind == "symlink":
                    archive.writestr(info, member.data, compress_type=zipfile.ZIP_DEFLATED)
                else:
                    archive.writestr(info, member.data, compress_type=zipfile.ZIP_DEFLATED)


def safe_destination(output, name):
    relative = PurePosixPath(name)
    if relative.is_absolute() or ".." in relative.parts:
        raise RuntimeError(f"Unsafe package path: {name}")
    return output.joinpath(*relative.parts)


def unpack_archive(path, output, members, platform):
    expected = {member.name: (member.mode, member.kind) for member in members}
    if platform == "linux":
        with tarfile.open(path) as archive:
            actual = {}
            for entry in archive:
                kind = "directory" if entry.isdir() else "symlink" if entry.issym() else "file" if entry.isfile() else "other"
                actual[entry.name] = (entry.mode, kind)
            if actual != expected:
                raise RuntimeError("Package file paths or modes differ from the manifest.")
            archive.extractall(output, filter="data")
    else:
        with zipfile.ZipFile(path) as archive:
            entries = archive.infolist()
            actual = {}
            for entry in entries:
                mode = (entry.external_attr >> 16) & 0o777
                file_type = stat.S_IFMT(entry.external_attr >> 16)
                kind = "directory" if entry.is_dir() or file_type == stat.S_IFDIR else "symlink" if file_type == stat.S_IFLNK else "file"
                actual[entry.filename] = (mode, kind)
            if actual != expected:
                raise RuntimeError("Package file paths or modes differ from the manifest.")
            for entry in entries:
                destination = safe_destination(output, entry.filename)
                mode, kind = actual[entry.filename]
                if kind == "directory":
                    destination.mkdir(parents=True, exist_ok=True)
                else:
                    destination.parent.mkdir(parents=True, exist_ok=True)
                    data = archive.read(entry)
                    if kind == "symlink":
                        os.symlink(data.decode("utf-8"), destination)
                    else:
                        destination.write_bytes(data)
                        destination.chmod(mode)


def verify_desktop_revision(desktop, work, env, revision):
    expected = revision if revision is not None else "unknown"
    if capture([desktop, "--build-revision"], cwd=work, env=env) != expected:
        raise RuntimeError(f"The packaged desktop does not report build revision {expected}.")


def verify_package(package, cli_path, desktop_path, version, work, check_pdf, revision):
    data = work / "data"
    report_dir = work / "reports"
    report_dir.mkdir()
    cache = work / "cache"
    cache.mkdir()
    env = dict(os.environ, FRONTDESK_DATA_DIR=str(data), XDG_CACHE_HOME=str(cache))
    cli = package / cli_path
    desktop = package / desktop_path
    for binary, name in ((cli, CLI), (desktop, DESKTOP)):
        if not binary.is_file():
            raise RuntimeError(f"The portable package is missing {binary.relative_to(package)}.")
        reported_version = capture([binary, "--version"], cwd=work, env=env)
        if reported_version != f"{name} {version}" and not (
            os.name == "nt" and name == DESKTOP and not reported_version
        ):
            raise RuntimeError(f"The packaged {name} does not match version {version}.")
    verify_desktop_revision(desktop, work, env, revision)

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
        export_env = dict(env, FRONTDESK_SOFFICE=str(work / "missing-soffice"))
        capture([cli, "--generate-pdf", report_dir], cwd=work, env=export_env)
        pdf = report_dir / f"{SAMPLE_REPORT}.pdf"
        require_text(pdf_text(pdf, work, env), "PDF", SAMPLE_ACTIVITY, SAMPLE_NOTE)
        verify_publication(cli, report, work, env)


def verify_publication(cli, report, work, env):
    reports = work / "daily"
    archive = work / "archive"
    reports.mkdir()
    original = report.read_bytes()
    capture([cli, "--shift", "2027-01-01", "1"], cwd=work, env=env)
    capture([cli, "--add-at", "08:00", "Opened January shift"], cwd=work, env=env)
    capture([cli, "--note", "January handoff"], cwd=work, env=env)
    capture([cli, "--generate", report.parent], cwd=work, env=env)
    january = report.parent / "202701011.docx"
    capture([cli, "--publish-batch", reports, archive, report, january], cwd=work, env=env)
    january_pdf = reports / "2027 Shift Reports" / "SHIFT REPORT - JANUARY 2027" / "202701011.pdf"
    require_text(pdf_text(january_pdf, work, env), "January PDF", "Opened January shift", "January handoff")
    if (archive / "202701" / january.name).read_bytes() != january.read_bytes():
        raise RuntimeError("The January archive differs from its source.")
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


def native_bundle(platform):
    # Tauri 2.13 may remove the intermediate .app when dmg is the sole target.
    # Keep both outputs so the portable archive can embed the actual app bundle.
    return {"linux": "deb", "macos": "app,dmg", "windows": "nsis"}[platform]


def build(target, platform):
    npm = shutil.which("npm.cmd" if os.name == "nt" else "npm")
    if not npm:
        raise RuntimeError("Node.js and npm are required. Install the frontend dependencies with npm ci first.")
    bundle = native_bundle(platform)
    # Build both binaries in the same Cargo invocation so their shared crates
    # are compiled once with the combined features.
    command = [
        npm, "run", "tauri", "--", "build",
        "--target", target,
        "--bundles", bundle,
        "--ci",
        "--", "--locked", "--package", DESKTOP, "--package", CLI,
    ]
    subprocess.run(command, cwd=FRONTEND, check=True, timeout=1800)


def native_artifact(bundle_root, platform):
    folder = {"linux": "deb", "macos": "dmg", "windows": "nsis"}[platform]
    suffix = {"linux": ".deb", "macos": ".dmg", "windows": ".exe"}[platform]
    candidates = sorted(
        path for path in (bundle_root / folder).glob("*")
        if path.is_file() and path.suffix.lower() == suffix
    )
    if len(candidates) != 1:
        raise RuntimeError(f"Expected one {folder} installer in {bundle_root / folder}; found {len(candidates)}.")
    return candidates[0]


def digest_file(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def stage_artifact(source, stage, name):
    destination = stage / name
    shutil.copy2(source, destination)
    digest = digest_file(destination)
    checksum = stage / f"{name}.sha256"
    checksum.write_bytes(f"{digest}  {name}\n".encode("ascii"))
    return digest


def package(args):
    revision = os.environ.get("FRONTDESK_BUILD_REVISION")
    validate_build_revision(revision)
    target = native_target(args.target)
    platform = TARGETS[target]
    metadata = json.loads(capture(["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]))
    version = package_version(metadata)
    target_dir = Path(metadata["target_directory"])
    build(target, platform)

    output = args.output_dir.resolve() if args.output_dir else target_dir / "dist"
    output.mkdir(parents=True, exist_ok=True)
    name = f"frontdesk-{version}-{target}"
    suffix = ".tar.gz" if platform == "linux" else ".zip"
    archive_name = name + suffix
    native_source = native_artifact(target_dir / target / "release/bundle", platform)
    native_name = native_installer_name(target)
    binaries = target_dir / target / "release"
    members, cli, desktop = bundle_members(binaries, platform, version, name)

    with tempfile.TemporaryDirectory(prefix=".frontdesk-package-", dir=output) as folder:
        stage = Path(folder)
        archive = stage / archive_name
        write_archive(archive, members, platform)
        extracted = stage / "unpacked"
        unpack_archive(archive, extracted, members, platform)
        verify_package(extracted / name, cli, desktop, version, stage, args.check_pdf, revision)
        portable_digest = digest_file(archive)
        checksum = stage / f"{archive_name}.sha256"
        checksum.write_bytes(f"{portable_digest}  {archive_name}\n".encode("ascii"))
        native_digest = stage_artifact(native_source, stage, native_name)
        for artifact in stage.iterdir():
            if artifact.is_file():
                artifact.replace(output / artifact.name)

    print(f"Verified {output / archive_name}")
    print(f"SHA-256 {portable_digest}")
    print(f"Native installer {output / native_name}")
    print(f"SHA-256 {native_digest}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=TARGETS, help="Expected native target for this toolchain")
    parser.add_argument("--output-dir", type=Path, help="Defaults to dist in the Cargo target directory")
    parser.add_argument("--check-pdf", action="store_true", help="Verify built-in PDF export and publishing with LibreOffice")
    args = parser.parse_args()
    try:
        package(args)
    except (OSError, RuntimeError, subprocess.SubprocessError, zipfile.BadZipFile, ElementTree.ParseError) as error:
        message = f"FrontDesk packaging failed. {error}"
        print(message, file=sys.stderr)
        if os.environ.get("GITHUB_ACTIONS") == "true":
            annotation = message.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
            print(f"::error title=FrontDesk packaging failed::{annotation}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
