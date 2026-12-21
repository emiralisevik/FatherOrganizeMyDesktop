"""Trains the Organizer (numpy only, CPU, deterministic seed).

usage: python train.py [--data data/dataset.jsonl] [--epochs 14] [--out runs/organizer.npz]
Run validate.py with --out first to produce data/dataset.jsonl.
"""
import argparse
import json
import os
import time

import numpy as np

from organizer_net import FIELDS, NUM_APP, Encoded, forward, init_params, predict

AUG_FIELD_DROP = {"x": 0.3, "t": 0.3, "p": 0.35, "d": 0.35, "c": 0.2, "ce": 0.2, "e": 0.03}


def augment(enc: Encoded, ids, rng):
    out = []
    for i in ids:
        f = enc.fields[i]
        keep = np.ones(len(f), bool)
        for name, p in AUG_FIELD_DROP.items():
            if rng.random() < p:
                keep &= f != FIELDS.index(name)
        # token-level dropout on name features, never dropping the kind token
        tok = (f == FIELDS.index("g")) | (f == FIELDS.index("n"))
        keep &= ~(tok & (rng.random(len(f)) < 0.12))
        out.append(enc.idx[i][keep])
    dense = enc.dense[ids].copy()
    no_usage = rng.random(len(ids)) < 0.5
    dense[no_usage, 6:12] = 0
    dense[no_usage, 6] = 1
    dense[rng.random(len(ids)) < 0.5, 12:21] = 0
    return out, dense


class Adam:
    def __init__(self, params, lr):
        self.lr, self.t = lr, 0
        self.m = {k: np.zeros_like(v) for k, v in params.items()}
        self.v = {k: np.zeros_like(v) for k, v in params.items()}

    def step(self, P, G, emb_rows=None):
        self.t += 1
        b1, b2, eps = 0.9, 0.999, 1e-8
        c1, c2 = 1 - b1 ** self.t, 1 - b2 ** self.t
        for k, g in G.items():
            if k == "emb":
                r = emb_rows  # lazy (sparse) Adam on touched rows only
                self.m[k][r] = b1 * self.m[k][r] + (1 - b1) * g
                self.v[k][r] = b2 * self.v[k][r] + (1 - b2) * g * g
                P[k][r] -= self.lr * (self.m[k][r] / c1) / (np.sqrt(self.v[k][r] / c2) + eps)
            else:
                g = g + 1e-5 * P[k] if k.startswith("w") else g
                self.m[k] = b1 * self.m[k] + (1 - b1) * g
                self.v[k] = b2 * self.v[k] + (1 - b2) * g * g
                P[k] -= self.lr * (self.m[k] / c1) / (np.sqrt(self.v[k] / c2) + eps)


def train_step(P, opt, idx, dense, y, yp, app, smooth=0.05):
    n = len(y)
    pc, pp, (flat, seg, lens, x, hp, h, mask) = forward(P, idx, dense, app)
    # label-smoothed cross-entropy within the valid family
    fam = mask.sum(1, keepdims=True)
    target = np.where(mask, smooth / fam, 0.0)
    target[np.arange(n), y] += 1 - smooth
    loss = -(target * np.log(pc + 1e-9)).sum() / n
    tp = np.full((n, 3), smooth / 3)
    tp[np.arange(n), yp] += 1 - smooth
    loss += 0.5 * -(tp * np.log(pp + 1e-9)).sum() / n
    dlc = (pc - target) / n
    dlp = 0.5 * (pp - tp) / n
    G = {"wc": dlc.T @ h, "bc": dlc.sum(0), "wp": dlp.T @ h, "bp": dlp.sum(0)}
    dh = dlc @ P["wc"] + dlp @ P["wp"]
    dhp = dh * (hp > 0)
    G["w1"] = dhp.T @ x
    G["b1"] = dhp.sum(0)
    dx = dhp @ P["w1"]
    dim = P["emb"].shape[1]
    de = dx[:, :dim] / lens[:, None]
    rows, inv = np.unique(flat, return_inverse=True)
    gr = np.zeros((len(rows), dim), np.float32)
    np.add.at(gr, inv, de[seg])
    G["emb"] = gr
    opt.step(P, G, emb_rows=rows)
    return loss


def main():
    ap = argparse.ArgumentParser()
    here = os.path.dirname(os.path.abspath(__file__))
    ap.add_argument("--data", default=os.path.join(here, "data", "dataset.jsonl"))
    ap.add_argument("--buckets", type=int, default=32768)
    ap.add_argument("--dim", type=int, default=16)
    ap.add_argument("--hidden", type=int, default=64)
    ap.add_argument("--epochs", type=int, default=14)
    ap.add_argument("--batch", type=int, default=256)
    ap.add_argument("--lr", type=float, default=3e-3)
    ap.add_argument("--seed", type=int, default=1234)
    ap.add_argument("--out", default=os.path.join(here, "runs", "organizer.npz"))
    a = ap.parse_args()
    rows = [json.loads(l) for l in open(a.data, encoding="utf-8")]
    tr = [r for r in rows if r["split"] == "train"]
    ev = [r for r in rows if r["split"] == "eval"]
    print(f"train {len(tr)}  eval {len(ev)}")
    t0 = time.time()
    etr, eev = Encoded(tr, a.buckets), Encoded(ev, a.buckets)
    print(f"encoded in {time.time() - t0:.1f}s")
    rng = np.random.default_rng(a.seed)
    P = init_params(a.buckets, a.dim, a.hidden, a.seed)
    opt = Adam(P, a.lr)
    history = []
    for ep in range(a.epochs):
        if ep == int(a.epochs * 0.7):
            opt.lr *= 0.3
        order = rng.permutation(len(etr))
        losses = []
        t0 = time.time()
        for s in range(0, len(order), a.batch):
            ids = order[s:s + a.batch]
            idx, dense = augment(etr, ids, rng)
            losses.append(train_step(P, opt, idx, dense, etr.y[ids], etr.yp[ids], etr.app[ids]))
        pc, pp = predict(P, eev)
        acc = float((pc.argmax(1) == eev.y).mean())
        pacc = float((pp.argmax(1) == eev.yp).mean())
        history.append({"epoch": ep + 1, "loss": float(np.mean(losses)), "eval_acc": acc, "eval_placement_acc": pacc})
        print(f"epoch {ep + 1:2d} loss {np.mean(losses):.4f} eval acc {acc:.4f} placement {pacc:.4f} ({time.time() - t0:.1f}s)")
    os.makedirs(os.path.dirname(a.out), exist_ok=True)
    np.savez_compressed(a.out, **P, config=json.dumps(vars(a)), history=json.dumps(history))
    print(f"saved {a.out}")


if __name__ == "__main__":
    main()
