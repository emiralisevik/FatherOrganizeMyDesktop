"""Organizer feature extraction. Python twin of src/organizer/features.rs.

Any change here must be mirrored in Rust; `make_feature_vectors.py` writes
shared test vectors that the Rust test-suite checks against.
"""
from __future__ import annotations

import math

DENSE_DIM = 22
MAX_FEATURES = 256
KINDS = ["shortcut", "executable", "file", "folder", "url", "virtual"]
APP_KINDS = {"shortcut", "executable", "url", "virtual"}
CATEGORIES = [
    "games", "development", "creative", "productivity", "communication", "browsers",
    "media", "utilities", "system", "misc_app",
    "documents", "images", "videos", "audio", "archives", "installers", "school",
    "code_project", "misc_file",
]
NUM_APP = 10
PLACEMENTS = ["pin", "group", "file_away"]


def fnv1a32(data: bytes) -> int:
    h = 0x811C9DC5
    for b in data:
        h ^= b
        h = (h * 0x01000193) & 0xFFFFFFFF
    return h


def tokens(s: str) -> list[str]:
    out, cur = [], []
    for ch in s.lower():
        if ch.isalnum():
            cur.append(ch)
        elif cur:
            out.append("".join(cur))
            cur = []
    if cur:
        out.append("".join(cur))
    return out


def file_stem(name: str) -> str:
    i = name.rfind(".")
    return name[:i] if i > 0 else name


def _trigrams(tok: str, out: list[str]) -> None:
    chars = list("<" + tok + ">")
    if len(chars) < 3:
        return
    for i in range(len(chars) - 2):
        out.append("g:" + "".join(chars[i:i + 3]))


def feature_strings(r: dict) -> list[str]:
    f: list[str] = []
    kind = r["kind"]
    f.append("k:" + kind)
    name = file_stem(r["name"]) if kind == "file" else r["name"]
    for t in tokens(name):
        _trigrams(t, f)
        f.append("n:" + t)
    if r.get("extension"):
        f.append("e:" + r["extension"].lower())
    if r.get("exe"):
        for t in tokens(file_stem(r["exe"])):
            f.append("x:" + t)
    if r.get("target"):
        parts = [p for p in r["target"].replace("/", "\\").split("\\") if p]
        for p in parts[max(0, len(parts) - 3):]:
            for t in tokens(p):
                f.append("t:" + t)
    if r.get("publisher"):
        for t in tokens(r["publisher"]):
            f.append("p:" + t)
    if r.get("description"):
        for t in tokens(r["description"]):
            f.append("d:" + t)
    for c in (r.get("folder_context") or [])[:12]:
        lc = c.lower()
        i = lc.rfind(".")
        if 0 < i and i + 1 < len(lc):
            f.append("ce:" + lc[i + 1:])
        f.append("c:" + lc)
    return f[:MAX_FEATURES]


def field_of(feature: str) -> str:
    return feature.split(":", 1)[0]


def hashed(features: list[str], buckets: int) -> list[int]:
    return [fnv1a32(s.encode("utf-8")) % buckets for s in features]


def dense_features(r: dict) -> list[float]:
    d = [0.0] * DENSE_DIM
    kind = r["kind"] if r["kind"] in KINDS else "file"
    d[KINDS.index(kind)] = 1.0
    usage = r.get("usage") or {}
    rc = usage.get("run_count") if usage else None
    if rc is None:
        ub = 0
    elif rc == 0:
        ub = 1
    elif rc <= 4:
        ub = 2
    elif rc <= 29:
        ub = 3
    else:
        ub = 4
    d[6 + ub] = 1.0
    days = usage.get("last_used_days") if usage else None
    if days is not None:
        d[11] = math.exp(-days / 30.0)
    colors = r.get("icon_colors")
    if colors and len(colors) == 9:
        d[12:21] = [float(c) for c in colors]
    if r.get("size_bytes") is not None:
        d[21] = math.log10(r["size_bytes"] + 1.0) / 10.0
    return d
