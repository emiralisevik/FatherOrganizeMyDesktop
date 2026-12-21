"""Local schema v1 checks for both corpora."""
import json
import math
import sys
from collections import Counter
from pathlib import Path

APPS = "games development creative productivity communication browsers media utilities system misc_app".split()
FILES = "documents images videos audio archives installers school code_project misc_file".split()
FIELDS = "id kind name target exe extension publisher description folder_context usage icon_colors size_bytes label secondary placement source".split()


def valid(row):
    assert set(row) == set(FIELDS)
    for key in "id name source".split():
        assert type(row[key]) is str and row[key].strip()
    for key in "target exe extension publisher description".split():
        assert row[key] is None or (type(row[key]) is str and row[key].strip())
    kind, label, placement = row["kind"], row["label"], row["placement"]
    assert kind in ("shortcut", "executable", "url", "virtual", "file", "folder")
    family = FILES if kind in ("file", "folder") else APPS
    assert label in family
    alt = row["secondary"]
    assert isinstance(alt, list) and len(alt) <= 2 and len(set(alt)) == len(alt)
    assert all(a in family and a != label for a in alt)
    assert placement in ("pin", "group", "file_away")
    assert kind != "virtual" or placement != "file_away"
    assert family is APPS or label == "code_project" or placement != "pin"
    ctx = row["folder_context"]
    assert isinstance(ctx, list) and len(ctx) <= 12
    assert all(type(s) is str and s.strip() for s in ctx)
    ext = row["extension"]
    if kind in ("folder", "virtual", "shortcut"):
        assert ext is None and row["size_bytes"] is None
    else:
        assert ext == (Path(row["name"]).suffix[1:].lower() or None)
    assert kind != "shortcut" or not row["name"].lower().endswith(".lnk")
    assert kind != "url" or (ext == "url" and row["target"])
    assert kind != "executable" or ext == "exe"
    assert label != "installers" or kind in ("file", "folder")
    assert not any(c in row["name"] for c in '<>:"/\\|?*')
    size = row["size_bytes"]
    assert size is None or (type(size) is int and size >= 0)
    usage = row["usage"]
    if usage is not None:
        assert set(usage) == {"run_count", "last_used_days"}
        assert all(v is None or (type(v) is int and v >= 0) for v in usage.values())
    colors = row["icon_colors"]
    if colors is not None:
        assert type(colors) is list and len(colors) == 9
        assert all(type(c) in (int, float) and c >= 0 for c in colors)
        assert math.isclose(sum(colors), 1, abs_tol=.02)


if __name__ == "__main__":
    ids = set()
    for path in sys.argv[1:]:
        counts = Counter()
        with open(path, encoding="utf-8") as stream:
            for i, line in enumerate(stream, 1):
                try:
                    item = json.loads(line)
                    valid(item)
                    assert item["id"] not in ids
                    ids.add(item["id"])
                    counts[item["label"]] += 1
                except Exception:
                    print(path, i, line[:500])
                    raise
        assert set(counts) == set(APPS + FILES)
        print(path, sum(counts.values()), counts)
