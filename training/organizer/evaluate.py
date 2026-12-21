"""Evaluates an exported Organizer model (.fomdm) and writes a markdown report:
accuracy, macro-F1, per-class precision/recall, confusion pairs, coverage at the
confidence threshold, model size, and numpy inference time (the Rust timings
come from `fomd.exe --bench`).

usage: python evaluate.py [--model ../../models/organizer.fomdm] [--data data/dataset.jsonl] [--extra file.jsonl ...]
"""
import argparse
import collections
import json
import os
import sys
import time

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "common"))
import fomd_model  # noqa: E402
from fomd_features import CATEGORIES  # noqa: E402
from organizer_net import Encoded, predict  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))


def report(name, rows, T, buckets, thr):
    enc = Encoded(rows, buckets)
    t0 = time.perf_counter()
    pc, pp = predict(T, enc)
    dt = (time.perf_counter() - t0) / max(len(rows), 1) * 1e6
    pred = pc.argmax(1)
    conf = pc.max(1)
    ok = pred == enc.y
    lines = [f"### {name}", "", f"rows: {len(rows)}", f"top-1 accuracy: **{ok.mean():.3f}**",
             f"top-2 accuracy: {np.mean([enc.y[i] in np.argsort(-pc[i])[:2] for i in range(len(rows))]):.3f}",
             f"placement accuracy: {(pp.argmax(1) == enc.yp).mean():.3f}",
             f"coverage at threshold {thr}: {(conf >= thr).mean():.3f}, accuracy above threshold: {ok[conf >= thr].mean() if (conf >= thr).any() else float('nan'):.3f}",
             f"numpy batch inference: {dt:.1f} µs/item", "",
             "| category | precision | recall | F1 | n |", "|---|---:|---:|---:|---:|"]
    f1s = []
    for c in range(19):
        tp = int(((pred == c) & (enc.y == c)).sum())
        fp = int(((pred == c) & (enc.y != c)).sum())
        fn = int(((pred != c) & (enc.y == c)).sum())
        n = int((enc.y == c).sum())
        if n == 0:
            continue
        p = tp / max(tp + fp, 1)
        r = tp / max(tp + fn, 1)
        f = 2 * p * r / max(p + r, 1e-9)
        f1s.append(f)
        lines.append(f"| {CATEGORIES[c]} | {p:.3f} | {r:.3f} | {f:.3f} | {n} |")
    lines.insert(4, f"macro-F1: {np.mean(f1s):.3f}")
    conf_pairs = collections.Counter((CATEGORIES[a], CATEGORIES[b]) for a, b in zip(enc.y, pred) if a != b)
    lines += ["", "most common confusions (true → predicted):", ""]
    lines += [f"- {a} → {b}: {n}" for (a, b), n in conf_pairs.most_common(8)]
    wrong = [(rows[i]["name"], CATEGORIES[enc.y[i]], CATEGORIES[pred[i]], float(conf[i])) for i in np.where(~ok)[0][:12]]
    lines += ["", "sample errors:", ""] + [f"- `{n}`: {t} → {p} ({c:.2f})" for n, t, p, c in wrong]
    return "\n".join(lines) + "\n"


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    ap = argparse.ArgumentParser()
    ap.add_argument("--model", default=os.path.join(HERE, "..", "..", "models", "organizer.fomdm"))
    ap.add_argument("--data", default=os.path.join(HERE, "data", "dataset.jsonl"))
    ap.add_argument("--extra", nargs="*", default=[])
    ap.add_argument("--out", default=os.path.join(HERE, "REPORT.md"))
    a = ap.parse_args()
    header, T = fomd_model.read(a.model)
    rows = [json.loads(l) for l in open(a.data, encoding="utf-8")]
    ev = [r for r in rows if r["split"] == "eval"]
    size = os.path.getsize(a.model)
    out = ["# Organizer evaluation report", "",
           f"model: `{os.path.basename(a.model)}` v{header['version']}, **{size / 1024:.0f} KiB** "
           f"(hashed buckets {header['buckets']}, dim {header['dim']}, hidden {header['hidden']}; embedding int8 per-row, rest f32)", "",
           "Splits are grouped by normalized item name, so eval names never appear in training.", ""]
    out.append(report("Eval split (all sources)", ev, T, header["buckets"], header["confidence_threshold"]))
    hand = [r for r in ev if r["source_file"].startswith("handwritten")]
    if hand:
        out.append(report("Eval split, Codex hand-written rows only", hand, T, header["buckets"], header["confidence_threshold"]))
    for path in a.extra:
        extra = [json.loads(l) for l in open(path, encoding="utf-8")]
        out.append(report(f"Extra: {os.path.basename(path)}", extra, T, header["buckets"], header["confidence_threshold"]))
    with open(a.out, "w", encoding="utf-8") as f:
        f.write("\n".join(out))
    print("\n".join(out[:12]))
    print(f"wrote {a.out}")


if __name__ == "__main__":
    main()
