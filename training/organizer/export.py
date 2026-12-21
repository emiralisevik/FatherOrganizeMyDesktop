"""Quantizes and exports the Organizer to models/organizer.fomdm, calibrates the
confidence threshold on the eval split, and writes a Rust parity file.

usage: python export.py [--weights runs/organizer.npz] [--data data/dataset.jsonl]
"""
import argparse
import json
import os
import sys

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "common"))
import fomd_model  # noqa: E402
from fomd_features import CATEGORIES, DENSE_DIM, PLACEMENTS  # noqa: E402
from organizer_net import Encoded, predict  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))


def calibrate(conf, correct, target=0.93):
    """Smallest threshold whose above-threshold accuracy reaches `target`."""
    for t in np.arange(0.50, 0.96, 0.01):  # floor: never trust a coin flip
        sel = conf >= t
        if sel.sum() and correct[sel].mean() >= target:
            return float(round(t, 2)), float(sel.mean()), float(correct[sel].mean())
    return 0.95, float((conf >= 0.95).mean()), float(correct[conf >= 0.95].mean() if (conf >= 0.95).any() else 0)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--weights", default=os.path.join(HERE, "runs", "organizer.npz"))
    ap.add_argument("--data", default=os.path.join(HERE, "data", "dataset.jsonl"))
    ap.add_argument("--out", default=os.path.join(ROOT, "models", "organizer.fomdm"))
    a = ap.parse_args()
    W = np.load(a.weights)
    cfg = json.loads(str(W["config"]))
    P = {k: W[k] for k in ["emb", "w1", "b1", "wc", "bc", "wp", "bp"]}
    rows = [json.loads(l) for l in open(a.data, encoding="utf-8")]
    ev = [r for r in rows if r["split"] == "eval"]
    eev = Encoded(ev, cfg["buckets"])

    # quantize exactly like the exporter, then evaluate the *quantized* model
    q, s = fomd_model.quantize_rows(P["emb"])
    Pq = dict(P)
    Pq["emb"] = fomd_model.dequantize_rows(q, s)
    pc, pp = predict(Pq, eev)
    conf = pc.max(1)
    correct = pc.argmax(1) == eev.y
    thr, coverage, acc_above = calibrate(conf, correct)
    metrics = {
        "eval_rows": len(ev),
        "eval_accuracy_quantized": float(correct.mean()),
        "eval_placement_accuracy_quantized": float((pp.argmax(1) == eev.yp).mean()),
        "confidence_threshold": thr,
        "coverage_at_threshold": coverage,
        "accuracy_above_threshold": acc_above,
    }
    header = {
        "model": "organizer",
        "version": "1.0.0",
        "buckets": cfg["buckets"],
        "dim": cfg["dim"],
        "hidden": cfg["hidden"],
        "dense_dim": DENSE_DIM,
        "categories": CATEGORIES,
        "placements": PLACEMENTS,
        "confidence_threshold": thr,
        "metrics": metrics,
    }
    os.makedirs(os.path.dirname(a.out), exist_ok=True)
    size = fomd_model.write(a.out, header, [
        ("emb", P["emb"], "i8"),
        ("w1", P["w1"], "f32"), ("b1", P["b1"], "f32"),
        ("wc", P["wc"], "f32"), ("bc", P["bc"], "f32"),
        ("wp", P["wp"], "f32"), ("bp", P["bp"], "f32"),
    ])
    metrics["file_bytes"] = size
    print(json.dumps(metrics, indent=2))

    # parity vectors: Rust must reproduce these probabilities from the exported file
    _, T = fomd_model.read(a.out)
    sample = ev[:40]
    pcs, pps = predict(T, Encoded(sample, cfg["buckets"]))
    parity = [{"record": {k: r.get(k) for k in ["kind", "name", "target", "exe", "extension", "publisher", "description", "folder_context", "usage", "icon_colors", "size_bytes"]},
               "category_probs": pcs[i].tolist(), "placement_probs": pps[i].tolist()} for i, r in enumerate(sample)]
    with open(os.path.join(HERE, "parity.json"), "w", encoding="utf-8") as f:
        json.dump(parity, f, ensure_ascii=False)
    with open(os.path.join(HERE, "runs", "export_metrics.json"), "w") as f:
        json.dump(metrics, f, indent=2)
    print(f"wrote {a.out} ({size} bytes) and parity.json")


if __name__ == "__main__":
    main()
