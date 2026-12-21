"""Quantizes (int8 per output channel) and exports the Inspector to
models/inspector.fomdm; writes a Rust parity file.

usage: python export.py [--weights runs/inspector.npz] [--data data]
"""
import argparse
import json
import os
import sys

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "common"))
import fomd_model  # noqa: E402
import inspector_net as net  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--weights", default=os.path.join(HERE, "runs", "inspector.npz"))
    ap.add_argument("--data", default=os.path.join(HERE, "data"))
    ap.add_argument("--out", default=os.path.join(ROOT, "models", "inspector.fomdm"))
    ap.add_argument("--approve-overall", type=float, default=0.62)
    ap.add_argument("--approve-min", type=float, default=0.30)
    ap.add_argument("--blend-analytic", type=float, default=0.0)
    a = ap.parse_args()
    W = np.load(a.weights)
    P = {k: W[k] for k in W.files if "." in k}
    layers = [{"type": "conv", "name": n, "stride": 2} for n, _, _ in net.LAYERS]
    layers += [{"type": "dense", "name": "f1", "act": "relu"}, {"type": "dense", "name": "f2", "act": "sigmoid"}]
    header = {
        "model": "inspector",
        "version": "1.0.0",
        "input": list(net.INPUT),
        "layers": layers,
        "criteria": ["alignment", "spacing", "balance", "group_separation", "clutter_density", "color_consistency",
                     "empty_space", "label_readability", "wallpaper_obstruction", "overall"],
        "approve_overall": a.approve_overall,
        "approve_min": a.approve_min,
        "blend_analytic": a.blend_analytic,
    }
    tensors = []
    for n, _, _ in net.LAYERS:
        tensors += [(n + ".w", P[n + ".w"], "i8"), (n + ".b", P[n + ".b"], "f32")]
    tensors += [("f1.w", P["f1.w"], "i8"), ("f1.b", P["f1.b"], "f32"), ("f2.w", P["f2.w"], "f32"), ("f2.b", P["f2.b"], "f32")]
    os.makedirs(os.path.dirname(a.out), exist_ok=True)
    size = fomd_model.write(a.out, header, tensors)
    print(f"wrote {a.out} ({size} bytes, {sum(v.size for v in P.values())} parameters)")
    _, T = fomd_model.read(a.out)
    ev = np.load(os.path.join(a.data, "eval.npz"))
    X = ev["X"][:4]
    y = net.predict(T, X)
    parity = [{"canvas": X[i].reshape(-1).tolist(), "scores": y[i].tolist()} for i in range(len(X))]
    with open(os.path.join(HERE, "parity.json"), "w") as f:
        json.dump(parity, f)
    print("wrote parity.json")


if __name__ == "__main__":
    main()
