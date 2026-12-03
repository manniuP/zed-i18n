#!/usr/bin/env python3
"""Scan Rust sources for UI strings that have no entry in the locale tables.

The runtime already reports untranslated strings when ``ZED_I18N_DEBUG=1``,
but that needs a compiled binary and a human clicking through the interface.
This scanner approximates the same answer statically by looking only at call
sites that route text through ``SharedString`` (labels, buttons, placeholders,
tooltips and menu items), which is what the translation hook actually covers.

Usage:
    python3 i18n_gap_scan.py                 # summary + first N missing keys
    python3 i18n_gap_scan.py --json out.json # machine-readable gap list
    python3 i18n_gap_scan.py --locale ja     # check a specific table
"""

from __future__ import annotations

import argparse
import json
import pathlib
import re
import sys
from collections import Counter

ROOT = pathlib.Path(__file__).resolve().parent
LOCALES = ROOT / "crates/zed_i18n/locales"

# Call sites whose text argument ends up in a SharedString, and therefore in the
# translation hook. Anything else (log lines, assertions, serde keys) is noise.
UI_CALL_SITES = re.compile(
    r"SharedString::(?:from|new)\s*\(|Label::new\s*\(|Button::new\s*\(|"
    r"set_placeholder_text\s*\(|\.label\s*\(|\.tooltip\s*\(|Tooltip::text\s*\(|"
    r"menu_item\s*\(|\.menu_label\s*\(",
)

STRING_LITERAL = re.compile(r'"((?:[^"\\]|\\.){2,200})"')

# Lines that look like UI strings but never reach SharedString, or reach it with
# interpolation that the table cannot cover.
NOISE_LINE = re.compile(
    r"log::|eprintln!|println!|tracing::|debug!|info!|warn!|error!|"
    r"panic!|assert|expect\(|unwrap_or_else|serde|sql|http|git2|"
    r"env::var|format!|include_str!|include_bytes!",
)

SKIP_DIRS = {"/tests/", "/examples/", "/benches/"}


def candidate_strings(path: pathlib.Path):
    try:
        text = path.read_text(encoding="utf-8", errors="ignore")
    except OSError:
        return

    # Test modules hold assertions and fixtures, not user-facing copy.
    for marker in ("#[cfg(test)]", "mod tests {"):
        if marker in text:
            text = text.split(marker, 1)[0]

    for line in text.splitlines():
        if not UI_CALL_SITES.search(line) or NOISE_LINE.search(line):
            continue
        for literal in STRING_LITERAL.findall(line):
            value = literal.replace('\\"', '"').replace("\\\\", "\\")
            if not looks_like_ui_text(value):
                continue
            yield value


def looks_like_ui_text(value: str) -> bool:
    if len(value) < 2 or len(value) > 90:
        return False
    if value.isupper() or value.islower():
        return False
    if not value[0].isalnum() and value[0] not in "…•":
        return False
    forbidden = set('{}%<>=\\')
    if forbidden & set(value):
        return False
    if any(token in value for token in ("::", "://", "0x", "()", "[]")):
        return False
    if value.endswith((";", ",", ":")):
        return False
    # Identifiers, paths and ids are not translated.
    if "/" in value or "\\" in value:
        return False
    words = value.split()
    if len(words) == 1 and (value.isidentifier() or value.endswith((".rs", ".json", ".toml"))):
        return False
    return True


def load_table(code: str) -> dict[str, str]:
    path = LOCALES / f"{code}.json"
    if not path.is_file():
        sys.exit(f"missing locale table: {path}")
    return json.loads(path.read_text(encoding="utf-8"))


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--locale", default="zh-CN")
    parser.add_argument("--json", dest="json_out")
    parser.add_argument("--limit", type=int, default=40)
    args = parser.parse_args()

    table = load_table(args.locale)
    counts: Counter[str] = Counter()
    files = 0
    for path in (ROOT / "crates").rglob("*.rs"):
        if any(token in str(path) for token in SKIP_DIRS):
            continue
        if "zed_i18n" in str(path):
            continue
        found = list(candidate_strings(path))
        if found:
            files += 1
        counts.update(found)

    missing = {text: n for text, n in counts.items() if text not in table}
    covered = len(counts) - len(missing)

    print(f"扫描文件: {files}")
    print(f"UI 候选字符串: {len(counts)}  已翻译: {covered}  缺失: {len(missing)}")
    print()
    for text, n in sorted(missing.items(), key=lambda item: (-item[1], item[0]))[: args.limit]:
        print(f"  [{n:3}处] {text}")

    if args.json_out:
        payload = {
            "locale": args.locale,
            "candidates": len(counts),
            "missing": len(missing),
            "keys": [
                {"text": text, "occurrences": n}
                for text, n in sorted(missing.items(), key=lambda item: (-item[1], item[0]))
            ],
        }
        pathlib.Path(args.json_out).write_text(
            json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8"
        )
        print(f"\n已写出 {args.json_out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
