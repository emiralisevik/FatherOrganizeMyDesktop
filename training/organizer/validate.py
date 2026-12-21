"""Validates organizer datasets against SCHEMA.md and assigns deterministic
train/eval splits grouped by normalized item stem (so variants of one app
never straddle the split).

usage: python validate.py data/handwritten.jsonl data/generated.jsonl [--out data/dataset.jsonl]
Exit code 1 if any row is invalid.
"""
import argparse
import collections
import json
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "common"))
from fomd_features import APP_KINDS, CATEGORIES, KINDS, NUM_APP, PLACEMENTS, file_stem, fnv1a32, tokens  # noqa: E402

APP_CATS = set(CATEGORIES[:NUM_APP])
FILE_CATS = set(CATEGORIES[NUM_APP:])
NOISE = {"shortcut", "copy", "lnk", "exe", "x64", "x86", "win64", "setup", "portable", "beta", "new", "old"}
EVAL_PERCENT = 20


def split_key(row: dict) -> str:
    name = file_stem(row["name"]) if row["kind"] == "file" else row["name"]
    toks = [t for t in tokens(name) if t not in NOISE and not t.isdigit() and not (t.startswith("v") and t[1:].replace(".", "").isdigit())]
    return " ".join(toks[:3]) or row["kind"]


def split_of(row: dict) -> str:
    return "eval" if fnv1a32(split_key(row).encode("utf-8")) % 100 < EVAL_PERCENT else "train"


def check(row: dict) -> list[str]:
    e = []
    for k in ["id", "kind", "name", "folder_context", "label", "secondary", "placement"]:
        if k not in row:
            e.append(f"missing {k}")
    if e:
        return e
    if row["kind"] not in KINDS:
        e.append(f"bad kind {row['kind']}")
    if not isinstance(row["name"], str) or not row["name"].strip():
        e.append("empty name")
    if row["label"] not in CATEGORIES:
        e.append(f"bad label {row['label']}")
    fam = APP_CATS if row["kind"] in APP_KINDS else FILE_CATS
    if row["label"] not in fam:
        e.append(f"label {row['label']} not valid for kind {row['kind']}")
    sec = row["secondary"]
    if not isinstance(sec, list) or len(sec) > 2 or any(s not in fam for s in sec) or row["label"] in sec:
        e.append(f"bad secondary {sec}")
    if row["placement"] not in PLACEMENTS:
        e.append(f"bad placement {row['placement']}")
    if row["kind"] == "virtual" and row["placement"] == "file_away":
        e.append("virtual items cannot be filed away")
    if row["kind"] in ("file", "folder") and row["placement"] == "pin" and row["label"] != "code_project":
        e.append("file/folder may not be pinned")
    if row["kind"] == "folder" and row.get("extension") is not None:
        e.append("folder with extension")
    ic = row.get("icon_colors")
    if ic is not None:
        if not isinstance(ic, list) or len(ic) != 9 or any((not isinstance(v, (int, float))) or v < 0 for v in ic) or abs(sum(ic) - 1) > 0.02:
            e.append("bad icon_colors")
    if not isinstance(row["folder_context"], list) or len(row["folder_context"]) > 12:
        e.append("bad folder_context")
    u = row.get("usage")
    if u is not None and (not isinstance(u, dict) or set(u) - {"run_count", "last_used_days"}):
        e.append("bad usage")
    return e


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("files", nargs="+")
    ap.add_argument("--out", default=None, help="write merged rows with a 'split' field")
    a = ap.parse_args()
    rows, bad, ids = [], 0, set()
    for path in a.files:
        with open(path, encoding="utf-8") as f:
            for ln, line in enumerate(f, 1):
                line = line.strip()
                if not line:
                    continue
                try:
                    row = json.loads(line)
                except json.JSONDecodeError as ex:
                    print(f"{path}:{ln}: invalid JSON: {ex}")
                    bad += 1
                    continue
                errs = check(row)
                uid = (os.path.basename(path), row.get("id"))
                if uid in ids:
                    errs.append("duplicate id")
                ids.add(uid)
                if errs:
                    bad += 1
                    if bad <= 50:
                        print(f"{path}:{ln}: {'; '.join(errs)}")
                    continue
                row["source_file"] = os.path.basename(path)
                row["split"] = split_of(row)
                rows.append(row)
    labels = collections.Counter((r["split"], r["label"]) for r in rows)
    print(f"valid rows: {len(rows)}  invalid: {bad}")
    print(f"{'label':<14}{'train':>8}{'eval':>8}")
    for c in CATEGORIES:
        print(f"{c:<14}{labels[('train', c)]:>8}{labels[('eval', c)]:>8}")
    if a.out:
        with open(a.out, "w", encoding="utf-8") as f:
            for r in rows:
                f.write(json.dumps(r, ensure_ascii=False) + "\n")
        print(f"wrote {a.out}")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
