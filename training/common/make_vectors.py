"""Writes cross-language test vectors checked by the Rust test-suite:
  training/common/feature_vectors.json  (organizer features)
  training/common/render_vectors.json   (preview renderer)
Run from the repo root:  python training/common/make_vectors.py
"""
import json
import os
import random
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(__file__))
from fomd_features import dense_features, feature_strings  # noqa: E402
from fomd_render import render  # noqa: E402

HERE = os.path.dirname(__file__)

RECORDS = [
    {"kind": "shortcut", "name": "Visual Studio Code - Shortcut", "target": "C:\\Users\\a\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe",
     "exe": "Code.exe", "publisher": "Microsoft Corporation", "description": "Visual Studio Code", "usage": {"run_count": 42, "last_used_days": 3},
     "icon_colors": [0, 0, 0, 0, 0.1, 0.8, 0, 0, 0.1]},
    {"kind": "file", "name": "Calc HW 7.pdf", "extension": "pdf", "size_bytes": 123456},
    {"kind": "folder", "name": "my-rust-app", "folder_context": [".git", "Cargo.toml", "src", "README.md"]},
    {"kind": "url", "name": "YouTube", "target": "https://www.youtube.com/feed/subscriptions"},
    {"kind": "virtual", "name": "Recycle Bin"},
    {"kind": "file", "name": "Ünïcødé résumé 履歴書 v2.0.docx", "extension": "docx"},
    {"kind": "shortcut", "name": "Discord (2)", "target": "%LocalAppData%/Discord/Update.exe", "usage": {"run_count": 0}},
    {"kind": "file", "name": ".hidden", "extension": None},
    {"kind": "executable", "name": "putty.exe", "exe": "putty.exe", "usage": {"run_count": 7, "last_used_days": None}},
    {"kind": "file", "name": "фото отпуск 🌴.jpg", "extension": "jpg"},
]


def feature_vectors():
    out = []
    for r in RECORDS:
        rr = {k: r.get(k) for k in ["kind", "name", "target", "exe", "extension", "publisher", "description", "usage", "icon_colors", "size_bytes"]}
        rr["folder_context"] = r.get("folder_context", [])
        out.append({"record": rr, "features": feature_strings(rr), "dense": dense_features(rr)})
    with open(os.path.join(HERE, "feature_vectors.json"), "w", encoding="utf-8") as f:
        json.dump(out, f, ensure_ascii=False, indent=1)


def render_vectors():
    rng = random.Random(7)
    cases = []
    setups = [
        ((0, 0, 1920, 1080), (0, 0, 1920, 1040), 96, 75, 100, 48),
        ((0, 0, 2560, 1440), (0, 0, 2560, 1392), 144, 113, 150, 72),
        ((1920, 0, 3200, 1024), (1920, 0, 3200, 984), 120, 94, 125, 60),
        ((0, 0, 3440, 1440), (0, 48, 3440, 1440), 96, 75, 100, 32),
    ]
    for full, work, dpi, cw, ch, ip in setups:
        wpw, wph = rng.randint(17, 60), rng.randint(9, 40)
        wp = np.array([[[rng.randrange(256) for _ in range(3)] for _ in range(wpw)] for _ in range(wph)], np.uint8)
        icons = []
        for _ in range(rng.randint(3, 25)):
            x = rng.randint(full[0] - 50, full[2] + 10)
            y = rng.randint(full[1] - 20, full[3])
            mini = np.array([[[rng.randrange(256) for _ in range(4)] for _ in range(8)] for _ in range(8)], np.uint8)
            icons.append((x, y, rng.randint(1, 40), mini))
        mon = {"full": list(full), "work": list(work), "dpi": dpi}
        img = render(mon, cw, ch, ip, wp, icons)
        cases.append({
            "monitor": {"full": dict(zip(["left", "top", "right", "bottom"], full)), "work": dict(zip(["left", "top", "right", "bottom"], work)), "primary": True, "dpi": dpi},
            "cell_w": cw, "cell_h": ch, "icon_px": ip,
            "wp_w": wpw, "wp_h": wph, "wp": wp.reshape(-1).tolist(),
            "icons": [[x, y, l, m.reshape(-1).tolist()] for x, y, l, m in icons],
            "canvas": img.reshape(-1).tolist(),
        })
    with open(os.path.join(HERE, "render_vectors.json"), "w") as f:
        json.dump(cases, f)


if __name__ == "__main__":
    feature_vectors()
    render_vectors()
    print("wrote feature_vectors.json and render_vectors.json")
