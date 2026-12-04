#!/usr/bin/env python3
"""Check Word rendering with a separate LibreOffice profile and disposable output."""

import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

TEMPLATE = Path(__file__).resolve().parents[1] / "legacy" / "tm" / "internal" / "template" / "Templates.docx"


def run(args, *, env=None):
    result = subprocess.run(
        args, env=env, capture_output=True, text=True, errors="replace", timeout=120
    )
    if result.returncode:
        details = result.stderr.strip() or result.stdout.strip()
        raise RuntimeError(f"{args[0]} exited with {result.returncode}: {details}")
    return result.stdout


def check(args):
    with tempfile.TemporaryDirectory(prefix="frontdesk-render-") as directory:
        work = Path(directory).resolve()
        source = work / "fixture.docx"
        shutil.copyfile(args.input, source)
        cache = work / "cache"
        cache.mkdir()
        environment = dict(os.environ, XDG_CACHE_HOME=str(cache), LC_ALL="C")
        run(
            [
                args.soffice,
                f"-env:UserInstallation={(work / 'profile').as_uri()}",
                "--headless",
                "--convert-to",
                "pdf:writer_pdf_Export",
                "--outdir",
                str(work),
                str(source),
            ],
            env=environment,
        )

        pdf = work / "fixture.pdf"
        if not pdf.is_file():
            raise RuntimeError("LibreOffice did not produce the expected PDF")

        info = run([args.pdfinfo, str(pdf)], env=environment)
        page_count = re.search(r"^Pages:\s+(\d+)\s*$", info, re.MULTILINE)
        page_count = int(page_count.group(1)) if page_count else None
        if page_count != args.pages:
            raise RuntimeError(f"expected {args.pages} PDF pages, found {page_count}")
        if not re.search(r"^Page size:\s+612 x 792 pts\b", info, re.MULTILINE):
            raise RuntimeError("expected a Letter-sized PDF")

        if args.expect_text:
            text = run([args.pdftotext, "-enc", "UTF-8", str(pdf), "-"], env=environment)
            text = " ".join(text.split())
            for expected in args.expect_text:
                if " ".join(expected.split()) not in text:
                    raise RuntimeError(f"expected PDF text {expected!r} was absent")

        print(f"Verified {args.input.name}: {page_count} Letter pages"
              f" and {len(args.expect_text)} expected text matches")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, default=TEMPLATE)
    parser.add_argument("--soffice", default="soffice")
    parser.add_argument("--pdfinfo", default="pdfinfo")
    parser.add_argument("--pdftotext", default="pdftotext")
    parser.add_argument("--pages", type=int, default=2)
    parser.add_argument("--expect-text", action="append", default=[])
    try:
        check(parser.parse_args())
    except (OSError, RuntimeError, subprocess.TimeoutExpired) as error:
        print(f"Report render check failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
