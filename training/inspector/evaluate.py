"""Evaluates an exported Inspector (.fomdm) on the held-out eval split
(unseen wallpaper families and icon sets) and writes REPORT.md.

Reports per-criterion MAE and correlation, approval agreement with the
analytic ground truth, pairwise preference accuracy, per-style averages,
model size and numpy inference time (Rust timings: `fomd.exe --bench`).
"""
import argparse
import os
import sys
import time

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "common"))
import fomd_model  # noqa: E402
import inspector_net as net  # noqa: E402
from generator import STYLES  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
NAMES = ["alignment", "spacing", "balance", "group_separation", "clutter_density", "color_consistency",
         "empty_space", "label_readability", "wallpaper_obstruction", "overall"]


def approve(s, ov, mn):
    keep = [i for i in range(9) if i != 5]
    return (s[:, 9] >= ov) & (s[:, keep] >= mn).all(1)


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    ap = argparse.ArgumentParser()
    ap.add_argument("--model", default=os.path.join(HERE, "..", "..", "models", "inspector.fomdm"))
    ap.add_argument("--data", default=os.path.join(HERE, "data"))
    ap.add_argument("--out", default=os.path.join(HERE, "REPORT.md"))
    a = ap.parse_args()
    header, T = fomd_model.read(a.model)
    ev = np.load(os.path.join(a.data, "eval.npz"))
    X, Y, S, pairs = ev["X"], ev["Y"], ev["style"], ev["pairs"]
    t0 = time.perf_counter()
    pred = net.predict(T, X)
    dt = (time.perf_counter() - t0) / len(X) * 1000
    ov, mn = header["approve_overall"], header["approve_min"]
    ta, pa = approve(Y, ov, mn), approve(pred, ov, mn)
    lines = ["# Inspector evaluation report", "",
             f"model: `{os.path.basename(a.model)}` v{header['version']}, **{os.path.getsize(a.model) / 1024:.0f} KiB**, "
             f"{sum(v.size for v in T.values())} parameters (conv/dense weights int8 per output channel)", "",
             f"eval samples: {len(X)} (wallpaper families and icon sets **not seen in training**)", "",
             f"approval agreement with analytic ground truth: **{(ta == pa).mean():.3f}** "
             f"(true approvals {ta.mean():.2f}, predicted {pa.mean():.2f}; false approvals {(pa & ~ta).mean():.3f}, false rejections {(~pa & ta).mean():.3f})",
             f"pairwise preference accuracy (A clearly better than B): **{(pred[pairs[:, 0], 9] > pred[pairs[:, 1], 9]).mean():.3f}** on {len(pairs)} pairs",
             f"numpy inference: {dt:.2f} ms/image", "",
             "| criterion | MAE | Pearson r |", "|---|---:|---:|"]
    for i, n in enumerate(NAMES):
        r = np.corrcoef(pred[:, i], Y[:, i])[0, 1] if Y[:, i].std() > 1e-6 else float("nan")
        lines.append(f"| {n} | {np.abs(pred[:, i] - Y[:, i]).mean():.3f} | {r:.3f} |")
    lines += ["", "Mean overall score by arrangement style (truth vs Inspector):", "", "| style | truth | inspector | n |", "|---|---:|---:|---:|"]
    for i, s in enumerate(STYLES):
        m = S == i
        if m.any():
            lines.append(f"| {s} | {Y[m, 9].mean():.2f} | {pred[m, 9].mean():.2f} | {m.sum()} |")
    text = "\n".join(lines) + "\n"
    with open(a.out, "w", encoding="utf-8") as f:
        f.write(text)
    print(text)


if __name__ == "__main__":
    main()
