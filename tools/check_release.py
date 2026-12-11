#!/usr/bin/env python3
"""Release conformance gate (AGENTS.md §Tests layer 3).

Checks, from the repo root:
  1. src/version.rs X.Y.Z literals == AGENTS.md "Current:" line's X.Y.Z
     == Cargo.toml X.Y.Z (+ newest simplechess-v* tag's X.Y.Z must not
     exceed it). B is generated per compilation by build.rs, so only
     X.Y.Z is compared here.
  2. Source-language rule: no non-ASCII prose in sources outside the
     src/l10n.rs table (the checkmark symbol is exempt).
  3. Offline rule: no process/network spawns reachable from src/.
  4. Every KEYS entry in l10n.rs has a row in the table.

Exit 0 = all good, 1 = mismatch (fail the release, do not tag).
Stdlib only. Run: python3 tools/check_release.py
"""
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FAILS = []


def fail(msg):
    FAILS.append(msg)
    print("MISMATCH:", msg)


version_rs = (ROOT / "src" / "version.rs").read_text(encoding="utf-8")


def const_u32(name):
    m = re.search(rf"pub const {name}: u32 = (\d+);", version_rs)
    return int(m.group(1)) if m else None


_major, _minor, _patch = const_u32("MAJOR"), const_u32("MINOR"), const_u32("PATCH")
if None in (_major, _minor, _patch):
    fail("version.rs: MAJOR/MINOR/PATCH constants not found")
    xyz = None
else:
    xyz = f"{_major}.{_minor}.{_patch}"

cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
cm = re.search(r'^version = "([\d.]+)"', cargo, re.M)
if not cm or cm.group(1) != xyz:
    fail(f"Cargo.toml version {cm.group(1) if cm else '?'} != version.rs {xyz}")

agents = (ROOT / "AGENTS.md").read_text(encoding="utf-8")
am = re.search(r"Current: `(\d+\.\d+\.\d+)\.(\d+)`", agents)
if not am or am.group(1) != xyz:
    fail(f"AGENTS.md Current: {am.group(0) if am else '?'} != version.rs {xyz}.x")

try:
    tags = subprocess.run(
        ["git", "tag", "--list", "simplechess-v*"],
        cwd=ROOT, capture_output=True, text=True, check=True,
    ).stdout.split()
except Exception:
    tags = []
def norm3(v):
    parts = (v.split(".") + ["0", "0", "0"])[:3]
    return tuple(int(p) for p in parts)


if tags and xyz:
    newest = max((t.removeprefix("simplechess-v") for t in tags), key=norm3)
    if norm3(newest) > norm3(xyz):
        fail(f"newest tag {newest} is ahead of version.rs {xyz}")

# Source-language scan: non-ASCII letters outside l10n.rs (symbols exempt).
for path in sorted((ROOT / "src").rglob("*.rs")):
    if path.name == "l10n.rs":
        continue
    text = path.read_text(encoding="utf-8")
    for i, line in enumerate(text.splitlines(), 1):
        if "✓" in line:
            line = line.replace("✓", "")
        bad = [c for c in line if ord(c) > 127 and c.isalpha()]
        if bad:
            fail(f"{path.relative_to(ROOT)}:{i}: non-English prose {''.join(bad)!r} (only src/l10n.rs may hold translated strings)")
            break

# Offline rule: no process spawns anywhere; sockets only in the
# feedback port module (src/feedback.rs, LAN/localhost bind).
for path in sorted((ROOT / "src").rglob("*.rs")):
    text = path.read_text(encoding="utf-8")
    if "Command::new" in text:
        fail(f"{path.relative_to(ROOT)}: forbidden offline-rule token Command::new")
    if path.name != "feedback.rs":
        for needle in ("TcpStream", "TcpListener", "UdpStream", "std::net"):
            if needle in text:
                fail(f"{path.relative_to(ROOT)}: socket token {needle} outside src/feedback.rs")

# l10n KEYS vs table rows.
l10n = (ROOT / "src" / "l10n.rs").read_text(encoding="utf-8")
keys_block = re.search(r"pub const KEYS: &\[&str\] = &\[(.*?)\];", l10n, re.S)
if keys_block:
    keys = re.findall(r'"([^"]+)"', keys_block.group(1))
    for key in keys:
        if f'"{key}" =>' not in l10n:
            fail(f"l10n.rs: KEYS entry {key} has no table row")

try:
    _bval = int((ROOT / "build-counter.txt").read_text(encoding="utf-8").strip())
except Exception:
    _bval = 0
print(f"version={xyz}.{_bval} cargo={cm.group(1) if cm else '?'} checked")
if FAILS:
    print(f"{len(FAILS)} PROBLEM(S) — do not release")
    sys.exit(1)
print("ALL CHECKS OK")
