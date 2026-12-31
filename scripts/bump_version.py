#!/usr/bin/env python3
"""Automated SemVer version bumping and CHANGELOG.md updates for csv-validate."""

from __future__ import annotations

import argparse
import datetime as dt
import pathlib
import re
import sys

WORKSPACE_PACKAGES = frozenset(
    {
        "csv-validate-core",
        "csv-validate-cli",
        "csv-validate-gui",
    }
)

TAG_PATTERN = re.compile(
    r"(?:^|[\s(\[,;:])#(major|minor|patch)(?=$|[\s)\],;:.!?])",
    re.IGNORECASE,
)

SEMVER_PATTERN = re.compile(r"^(\d+)\.(\d+)\.(\d+)$")

BUMP_PRECEDENCE = ("major", "minor", "patch")


def detect_bump(message: str) -> str:
    """Return 'major', 'minor', or 'patch' from commit/PR text; default to 'minor'."""
    found = {match.group(1).lower() for match in TAG_PATTERN.finditer(message or "")}
    for kind in BUMP_PRECEDENCE:
        if kind in found:
            return kind
    return "minor"


def bump_semver(version: str, bump: str) -> str:
    """Bump a strict MAJOR.MINOR.PATCH version string."""
    match = SEMVER_PATTERN.match(version.strip())
    if not match:
        raise ValueError(f"Invalid semantic version: {version!r} (expected MAJOR.MINOR.PATCH)")
    major, minor, patch = (int(part) for part in match.groups())
    if bump == "major":
        return f"{major + 1}.0.0"
    if bump == "minor":
        return f"{major}.{minor + 1}.0"
    if bump == "patch":
        return f"{major}.{minor}.{patch + 1}"
    raise ValueError(f"Unsupported bump kind: {bump!r}")


def _workspace_package_span(cargo_toml_text: str) -> tuple[int, int]:
    """Locate the start and end character offsets of the [workspace.package] section."""
    header_match = re.search(r"(?m)^\[workspace\.package\]\s*$", cargo_toml_text)
    if not header_match:
        raise ValueError("Could not find [workspace.package] section in Cargo.toml")
    start = header_match.end()
    next_header = re.search(r"(?m)^\[[^\]]+\]\s*$", cargo_toml_text[start:])
    end = start + next_header.start() if next_header else len(cargo_toml_text)
    return start, end


def read_workspace_version(cargo_toml_text: str) -> str:
    """Read the version string inside [workspace.package] in Cargo.toml."""
    start, end = _workspace_package_span(cargo_toml_text)
    section = cargo_toml_text[start:end]
    ver_match = re.search(r'(?m)^version\s*=\s*"([^"]+)"', section)
    if not ver_match:
        raise ValueError("Could not find version entry inside [workspace.package]")
    return ver_match.group(1)


def update_workspace_version(cargo_toml_text: str, new_version: str) -> str:
    """Update only the version entry inside [workspace.package] in Cargo.toml."""
    start, end = _workspace_package_span(cargo_toml_text)
    section = cargo_toml_text[start:end]
    updated_section, count = re.subn(
        r'(?m)^(version\s*=\s*)"[^"]+"',
        rf'\1"{new_version}"',
        section,
        count=1,
    )
    if count != 1:
        raise ValueError("Could not update version entry inside [workspace.package]")
    return cargo_toml_text[:start] + updated_section + cargo_toml_text[end:]


def update_cargo_lock(
    cargo_lock_text: str,
    workspace_packages: set[str] | frozenset[str],
    new_version: str,
) -> str:
    """Update version entries only for workspace [[package]] blocks in Cargo.lock."""
    parts = re.split(r"(?m)(?=^\[\[package\]\]\s*$)", cargo_lock_text)
    updated_parts: list[str] = []
    for part in parts:
        if part.startswith("[[package]]"):
            name_match = re.search(r'(?m)^name\s*=\s*"([^"]+)"', part)
            if name_match and name_match.group(1) in workspace_packages:
                part, _ = re.subn(
                    r'(?m)^(version\s*=\s*)"[^"]+"',
                    rf'\1"{new_version}"',
                    part,
                    count=1,
                )
        updated_parts.append(part)
    return "".join(updated_parts)


def clean_commit_summary(subject: str) -> str:
    """Strip #major/#minor/#patch tags and normalize whitespace for changelog entries."""
    cleaned = TAG_PATTERN.sub(
        lambda m: m.group(0)[0] if m.group(0)[0] in " \t([,;:" else "",
        subject,
    )
    cleaned = re.sub(r"\(\s*\)", "", cleaned)
    cleaned = re.sub(r"\s{2,}", " ", cleaned)
    return cleaned.strip(" \t-,;:")


def prepend_changelog(
    changelog_text: str,
    new_version: str,
    release_date: str,
    entries: list[str],
) -> str:
    """Insert a new release section before the first existing '## ' heading."""
    cleaned_entries = [clean_commit_summary(e) for e in entries]
    bullets = [f"- {item}" for item in cleaned_entries if item]
    if not bullets:
        bullets = [f"- Release v{new_version}"]

    if re.search(rf"(?m)^## \[{re.escape(new_version)}\]", changelog_text):
        raise ValueError(
            f"CHANGELOG.md already contains an entry for version {new_version}."
        )

    new_section = f"## [{new_version}] - {release_date}\n\n" + "\n".join(bullets) + "\n"

    heading_match = re.search(r"(?m)^##\s+", changelog_text)
    if heading_match:
        idx = heading_match.start()
        prefix = changelog_text[:idx].rstrip() + "\n\n"
        suffix = changelog_text[idx:]
        return f"{prefix}{new_section}\n{suffix}"

    base = changelog_text.rstrip()
    if base:
        return f"{base}\n\n{new_section}"
    return f"# Changelog\n\n{new_section}"


def _write_github_output(path: pathlib.Path, values: dict[str, str]) -> None:
    with path.open("a", encoding="utf-8") as fh:
        for key, value in values.items():
            fh.write(f"{key}={value}\n")


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Bump workspace SemVer version and prepend CHANGELOG.md entry."
    )
    parser.add_argument(
        "--repo-root",
        type=pathlib.Path,
        default=pathlib.Path("."),
        help="Repository root directory (default: current directory).",
    )
    parser.add_argument(
        "--message",
        default="",
        help="Full commit or PR message text scanned for #major/#minor/#patch tags.",
    )
    parser.add_argument(
        "--bump",
        choices=BUMP_PRECEDENCE,
        default=None,
        help="Override SemVer bump level instead of scanning --message.",
    )
    parser.add_argument(
        "--version",
        default=None,
        help="Explicit strict MAJOR.MINOR.PATCH version override.",
    )
    parser.add_argument(
        "--entry",
        dest="entries",
        action="append",
        default=[],
        help="Changelog bullet line (repeatable). Defaults to first line of --message.",
    )
    parser.add_argument(
        "--date",
        default=dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%d"),
        help="Release date in YYYY-MM-DD format (default: today UTC).",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Compute and print version bump without modifying files.",
    )
    parser.add_argument(
        "--github-output",
        type=pathlib.Path,
        default=None,
        help="Optional path to GitHub Actions $GITHUB_OUTPUT file.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    repo_root = args.repo_root.resolve()
    cargo_toml_path = repo_root / "Cargo.toml"
    cargo_lock_path = repo_root / "Cargo.lock"
    changelog_path = repo_root / "CHANGELOG.md"

    cargo_toml_text = cargo_toml_path.read_text(encoding="utf-8")
    old_version = read_workspace_version(cargo_toml_text)
    if args.version is not None:
        explicit_version = args.version.strip()
        if not SEMVER_PATTERN.match(explicit_version):
            raise ValueError(
                f"Invalid semantic version: {args.version!r} (expected MAJOR.MINOR.PATCH)"
            )
        if explicit_version == old_version:
            raise ValueError(
                f"Explicit version {explicit_version!r} matches current workspace version."
            )
        bump_kind = "explicit"
        new_version = explicit_version
    elif args.bump is not None:
        bump_kind = args.bump
        new_version = bump_semver(old_version, bump_kind)
    else:
        bump_kind = detect_bump(args.message)
        new_version = bump_semver(old_version, bump_kind)
    tag = f"v{new_version}"

    entries = list(args.entries)
    if not entries:
        first_line = next(
            (line.strip() for line in args.message.splitlines() if line.strip()),
            "",
        )
        if first_line:
            entries = [first_line]

    print(f"old_version={old_version}")
    print(f"bump_kind={bump_kind}")
    print(f"new_version={new_version}")
    print(f"tag={tag}")

    if not args.dry_run:
        cargo_toml_path.write_text(
            update_workspace_version(cargo_toml_text, new_version),
            encoding="utf-8",
        )
        if cargo_lock_path.is_file():
            cargo_lock_text = cargo_lock_path.read_text(encoding="utf-8")
            cargo_lock_path.write_text(
                update_cargo_lock(cargo_lock_text, WORKSPACE_PACKAGES, new_version),
                encoding="utf-8",
            )
        changelog_text = (
            changelog_path.read_text(encoding="utf-8")
            if changelog_path.is_file()
            else "# Changelog\n"
        )
        changelog_path.write_text(
            prepend_changelog(changelog_text, new_version, args.date, entries),
            encoding="utf-8",
        )

    if args.github_output is not None:
        _write_github_output(
            args.github_output,
            {
                "old_version": old_version,
                "new_version": new_version,
                "bump_kind": bump_kind,
                "tag": tag,
            },
        )

    return 0


if __name__ == "__main__":
    sys.exit(main())
