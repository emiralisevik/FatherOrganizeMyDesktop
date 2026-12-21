"""Trains the Inspector CNN on generator output (numpy, CPU).

Loss = weighted MSE on the 10 criterion scores
     + margin ranking loss on "overall" for preference pairs (A clearly better than B).

usage: python train.py [--data data] [--epochs 12] [--out runs/inspector.npz]
"""
import argparse
import json
import os
import time

import numpy as np

import inspector_net as net

CRIT_W = np.array([1, 1, 1, 1, 1, 0.5, 1, 1, 1, 2], np.float32)


class Adam:
    def __init__(self, P, lr):
        self.lr, self.t = lr, 0
        self.m = {k: np.zeros_like(v) for k, v in P.items()}
        self.v = {k: np.zeros_like(v) for k, v in P.items()}

    def step(self, P, G):
        self.t += 1
        c1, c2 = 1 - 0.9 ** self.t, 1 - 0.999 ** self.t
        for k, g in G.items():
            if k.endswith(".w"):
                g = g + 1e-5 * P[k]
            self.m[k] = 0.9 * self.m[k] + 0.1 * g
            self.v[k] = 0.999 * self.v[k] + 0.001 * g * g
            P[k] -= self.lr * (self.m[k] / c1) / (np.sqrt(self.v[k] / c2) + 1e-8)


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    ap = argparse.ArgumentParser()
    ap.add_argument("--data", default=os.path.join(here, "data"))
    ap.add_argument("--epochs", type=int, default=12)
    ap.add_argument("--batch", type=int, default=64)
    ap.add_argument("--lr", type=float, default=1.5e-3)
    ap.add_argument("--seed", type=int, default=7)
    ap.add_argument("--rank-weight", type=float, default=0.5)
    ap.add_argument("--out", default=os.path.join(here, "runs", "inspector.npz"))
    a = ap.parse_args()
    tr = np.load(os.path.join(a.data, "train.npz"))
    ev = np.load(os.path.join(a.data, "eval.npz"))
    X, Y = tr["X"], tr["Y"]
    Xe, Ye = ev["X"], ev["Y"]
    print(f"train {len(X)}  eval {len(Xe)}")
    rng = np.random.default_rng(a.seed)
    P = net.init(a.seed)
    opt = Adam(P, a.lr)
    n_ctx = len(X) // 2  # samples come in context pairs (2i, 2i+1)
    history = []
    for ep in range(a.epochs):
        if ep == int(a.epochs * 0.6) or ep == int(a.epochs * 0.85):
            opt.lr *= 0.35
        order = rng.permutation(n_ctx)
        t0 = time.time()
        losses = []
        half = a.batch // 2
        for s in range(0, n_ctx, half):
            ctx = order[s:s + half]
            ids = np.stack([2 * ctx, 2 * ctx + 1], 1).reshape(-1)
            x = net.to_input(X[ids])
            y = Y[ids]
            out, cache = net.forward(P, x, train=True)
            n = len(ids)
            diff = out - y
            loss = float((CRIT_W * diff ** 2).sum() / n)
            dout = 2 * CRIT_W * diff / n
            # pairwise ranking on overall (index 9) within each context
            ya, yb = y[0::2, 9], y[1::2, 9]
            oa, ob = out[0::2, 9], out[1::2, 9]
            valid = np.abs(ya - yb) > 0.08
            sign = np.sign(ya - yb)
            margin = 0.5 * np.abs(ya - yb)
            viol = valid & (margin - sign * (oa - ob) > 0)
            if viol.any():
                loss += a.rank_weight * float((margin - sign * (oa - ob))[viol].sum() / n)
                g = np.zeros(len(ya), np.float32)
                g[viol] = -a.rank_weight * sign[viol] / n
                dout[0::2, 9] += g
                dout[1::2, 9] -= g
            dpre = dout * out * (1 - out)
            G = net.backward(P, dpre, cache)
            opt.step(P, G)
            losses.append(loss)
        pe = net.predict(P, Xe)
        mae = np.abs(pe - Ye).mean(0)
        pairs = ev["pairs"]
        rank_acc = float((pe[pairs[:, 0], 9] > pe[pairs[:, 1], 9]).mean()) if len(pairs) else float("nan")
        history.append({"epoch": ep + 1, "loss": float(np.mean(losses)), "eval_mae": mae.tolist(), "eval_pair_acc": rank_acc})
        print(f"epoch {ep + 1:2d} loss {np.mean(losses):.4f} eval MAE overall {mae[9]:.3f} mean {mae.mean():.3f} pair-acc {rank_acc:.3f} ({time.time() - t0:.0f}s)", flush=True)
    os.makedirs(os.path.dirname(a.out), exist_ok=True)
    np.savez_compressed(a.out, **P, config=json.dumps(vars(a)), history=json.dumps(history))
    print(f"saved {a.out}")


if __name__ == "__main__":
    main()
