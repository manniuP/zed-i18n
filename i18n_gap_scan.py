#!/usr/bin/env python3
"""Find UI strings that have no entry in the locale tables.

Two strategies are available:

``broad`` (default)
    Consider every string literal, then filter out the shapes that are never
    translated (identifiers, paths, format fragments, log and error text).
    Settings pages build their labels through a wide range of field builders
    (SwitchField, DropdownField, …), so an allow-list of call sites always lags
    behind and silently misses whole panels.

``callsite``
    Only look at call sites known to route text through SharedString. Fewer
    false positives, but incomplete.

Usage:
    python3 i18n_gap_scan.py                 # summary + first N missing keys
    python3 i18n_gap_scan.py --json out.json # machine-readable gap list
    python3 i18n_gap_scan.py --locale ja     # check a specific table
    python3 i18n_gap_scan.py --mode callsite # narrower scan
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

CALL_SITES = re.compile(
    # Field builders used by the settings pages. Matching only known string
    # entry points keeps HTTP headers, MIME types and fixture data out.
    r"\b[A-Z]\w*Field::new\s*\(|\bCheckbox::new\s*\(|\bLabel::new\s*\(|"
    r"\bButton::new\s*\(|\bIconButton::new\s*\(|\bTooltip::text\s*\(|"
    r"\bSharedString::(?:from|new)\s*\(|"
    r"\bset_placeholder_text\s*\(|\bmenu_item\s*\(|"
    r"\.description\s*\(|\.placeholder\s*\(|\.label\s*\(|"
    r"\.tooltip\s*\(|\.menu_label\s*\(|\.help_text\s*\(",
)


def call_arguments(text: str, open_paren: int) -> str:
    """Return the argument list of the call whose '(' sits at `open_paren`."""
    depth = 0
    in_string = False
    escaped = False
    index = open_paren
    while index < len(text):
        ch = text[index]
        if in_string:
            if escaped:
                escaped = False
            elif ch == "\\":
                escaped = True
            elif ch == '"':
                in_string = False
        else:
            if ch == '"':
                in_string = True
            elif ch == "(":
                depth += 1
            elif ch == ")":
                depth -= 1
                if depth == 0:
                    return text[open_paren + 1 : index]
        index += 1
    return text[open_paren + 1 :]

STRING_LITERAL = re.compile(r'"((?:[^"\\]|\\.){2,200})"')

# Copy is often hoisted into a const so several fields can share it. Such
# strings still reach the translation hook through From<&str> at render time,
# but they never appear in argument position.
CONST_DEF = re.compile(
    r"^\s*(?:pub(?:\(crate\))?\s+)?(?:const|static)\s+[A-Z][A-Z0-9_]*\s*:\s*&(?:'static\s+)?str\s*=\s*",
)

# Text that never reaches the UI layer: logging, assertions, serde plumbing,
# SQL, URLs, env lookups. Interpolated strings cannot be keyed either.
NOISE_LINE = re.compile(
    r"log::|eprintln!|println!|dbg!|tracing::|debug!|info!|warn!|error!|"
    r"panic!|assert|expect\(|unwrap_or_else|anyhow!|bail!|thiserror|"
    r"serde\(|serde_json|sql|rusqlite|http|reqwest|git2|"
    r"env::var|option_env!|include_str!|include_bytes!|"
    r"^\s*(?:use|mod|pub use|extern crate|type|impl|trait|struct|enum|const|static)\b",
)

FILE_NAME = re.compile(r"\.(?:rs|json|jsonc|toml|md|yml|yaml|txt|dmg|exe|gz|zip|tar|png|svg|lock)$")

SKIP_DIRS = {"/tests/", "/examples/", "/benches/"}

_PROTECTED: set[str] | None = None


def protected_names() -> set[str]:
    """Strings that name a resource rather than describe it.

    Theme, icon-theme and font names are looked up in registries by their exact
    string, so translating one turns it into a missing-resource error. Collect
    them from the shipped settings defaults so new defaults are covered
    automatically.
    """
    global _PROTECTED
    if _PROTECTED is not None:
        return _PROTECTED
    names: set[str] = set()
    defaults = ROOT / "assets/settings/default.json"
    if defaults.is_file():
        text = defaults.read_text(encoding="utf-8", errors="ignore")
        names.update(m.group(2) for m in re.finditer(r'"([^"]+)"\s*:\s*"([^"]*)"', text))
    names.update({"Zed (Default)", "One Dark", "One Light"})
    names.discard("")
    _PROTECTED = names
    return names


def looks_like_ui_text(value: str) -> bool:
    if len(value) < 2 or len(value) > 120:
        return False
    if not value[0].isalpha():
        return False
    if value.isupper() or value.islower():
        return False
    if FILE_NAME.search(value):
        return False
    if set('{}%<>=\\') & set(value):
        return False
    if any(token in value for token in ("::", "://", "()", "[]", "0x", "#[", "&")):
        return False
    if value.endswith((";", ",", ":", "=>")):
        return False
    if "/" in value:
        return False
    # A lone identifier, crate name or key is not copy.
    if " " not in value and (value.isidentifier() or len(value) < 4):
        return False
    if re.fullmatch(r"[a-z0-9_\-]+", value):
        return False
    if value in protected_names():
        return False
    return True


def iter_literals(text: str):
    for line in text.splitlines():
        if NOISE_LINE.search(line):
            continue
        for literal in STRING_LITERAL.findall(line):
            yield literal.replace('\\"', '"').replace("\\\\", "\\")


def candidate_strings(path: pathlib.Path, mode: str):
    try:
        text = path.read_text(encoding="utf-8", errors="ignore")
    except OSError:
        return
    for marker in ("#[cfg(test)]", "mod tests {"):
        if marker in text:
            text = text.split(marker, 1)[0]

    if mode == "hybrid" and "settings_ui" in str(path):
        # Settings pages render almost nothing but copy, and they pass it
        # through helpers whose names vary, so argument position is the reliable
        # signal here.
        mode = "args"

    if mode in ("hybrid", "args", "callsite"):
        for line in text.splitlines():
            if not CONST_DEF.match(line):
                continue
            for literal in STRING_LITERAL.findall(line):
                value = literal.replace('\\"', '"').replace("\\\\", "\\")
                if looks_like_ui_text(value):
                    yield value

    if mode == "broad":
        for value in iter_literals(text):
            if looks_like_ui_text(value):
                yield value
        return

    if mode == "args":
        # Any literal that is an argument (first or later) is a plausible UI
        # string. Enumerating builders never converges: settings pages route
        # copy through helpers such as render_list_section(...).
        for match in STRING_LITERAL.finditer(text):
            index = match.start() - 1
            while index >= 0 and text[index] in " \t\r\n":
                index -= 1
            if index < 0 or text[index] not in "(,":
                continue
            value = match.group(1).replace('\\"', '"').replace("\\\\", "\\")
            if looks_like_ui_text(value):
                yield value
        return

    for match in CALL_SITES.finditer(text):
        open_paren = text.find("(", match.start())
        if open_paren < 0:
            continue
        for literal in STRING_LITERAL.findall(call_arguments(text, open_paren)):
            value = literal.replace('\\"', '"').replace("\\\\", "\\")
            if looks_like_ui_text(value):
                yield value


def load_table(code: str) -> dict[str, str]:
    path = LOCALES / f"{code}.json"
    if not path.is_file():
        sys.exit(f"missing locale table: {path}")
    return json.loads(path.read_text(encoding="utf-8"))


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--locale", default="zh-CN")
    parser.add_argument("--mode", choices=("hybrid", "args", "callsite", "broad"), default="hybrid")
    parser.add_argument("--json", dest="json_out")
    parser.add_argument("--limit", type=int, default=40)
    args = parser.parse_args()

    table = load_table(args.locale)
    counts: Counter[str] = Counter()
    for path in (ROOT / "crates").rglob("*.rs"):
        if any(token in str(path) for token in SKIP_DIRS):
            continue
        if "zed_i18n" in str(path):
            continue
        counts.update(candidate_strings(path, args.mode))

    missing = {text: n for text, n in counts.items() if text not in table}
    print(f"模式: {args.mode}")
    print(f"UI 候选字符串: {len(counts)}  已翻译: {len(counts) - len(missing)}  缺失: {len(missing)}")
    print()
    for text, n in sorted(missing.items(), key=lambda item: (-item[1], item[0]))[: args.limit]:
        print(f"  [{n:3}处] {text}")

    if args.json_out:
        payload = {
            "locale": args.locale,
            "mode": args.mode,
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
