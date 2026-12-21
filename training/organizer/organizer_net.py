"""Organizer network in numpy: hashed embedding bag (fastText style) + one
hidden layer + two heads. Shared by train/evaluate/export."""
from __future__ import annotations

import os
import sys

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "common"))
from fomd_features import (APP_KINDS, CATEGORIES, DENSE_DIM, NUM_APP, PLACEMENTS,  # noqa: E402
                           dense_features, feature_strings, field_of, hashed)

FIELDS = ["k", "g", "n", "e", "x", "t", "p", "d", "c", "ce"]


class Encoded:
    """Pre-hashed dataset."""

    def __init__(self, rows: list[dict], buckets: int):
        self.idx, self.fields, self.dense, self.y, self.yp, self.app = [], [], [], [], [], []
        for r in rows:
            fs = feature_strings(r)
            self.idx.append(np.array(hashed(fs, buckets), np.int64))
            self.fields.append(np.array([FIELDS.index(field_of(f)) for f in fs], np.int8))
            self.dense.append(dense_features(r))
            self.y.append(CATEGORIES.index(r["label"]) if "label" in r else 0)
            self.yp.append(PLACEMENTS.index(r["placement"]) if "placement" in r else 1)
            self.app.append(r["kind"] in APP_KINDS)
        self.dense = np.array(self.dense, np.float32)
        self.y = np.array(self.y)
        self.yp = np.array(self.yp)
        self.app = np.array(self.app)

    def __len__(self):
        return len(self.y)


def init_params(buckets, dim, hidden, seed=0):
    rng = np.random.default_rng(seed)
    inp = dim + DENSE_DIM
    return {
        "emb": (rng.standard_normal((buckets, dim)) * 0.1).astype(np.float32),
        "w1": (rng.standard_normal((hidden, inp)) * np.sqrt(2.0 / inp)).astype(np.float32),
        "b1": np.zeros(hidden, np.float32),
        "wc": (rng.standard_normal((19, hidden)) * np.sqrt(1.0 / hidden)).astype(np.float32),
        "bc": np.zeros(19, np.float32),
        "wp": (rng.standard_normal((3, hidden)) * np.sqrt(1.0 / hidden)).astype(np.float32),
        "bp": np.zeros(3, np.float32),
    }


def family_mask(app: np.ndarray) -> np.ndarray:
    m = np.zeros((len(app), 19), bool)
    m[app, :NUM_APP] = True
    m[~app, NUM_APP:] = True
    return m


def forward(P, idx_list, dense, app):
    """Returns (cat_probs, place_probs, cache)."""
    n = len(idx_list)
    lens = np.array([max(len(i), 1) for i in idx_list])
    flat = np.concatenate([i if len(i) else np.zeros(1, np.int64) for i in idx_list])
    seg = np.repeat(np.arange(n), lens)
    starts = np.concatenate([[0], np.cumsum(lens)[:-1]])
    e = np.add.reduceat(P["emb"][flat], starts, axis=0) / lens[:, None]
    x = np.concatenate([e, dense], 1)
    hp = x @ P["w1"].T + P["b1"]
    h = np.maximum(hp, 0)
    lc = h @ P["wc"].T + P["bc"]
    mask = family_mask(app)
    lc = np.where(mask, lc, -1e9)
    lc -= lc.max(1, keepdims=True)
    pc = np.exp(lc) * mask
    pc /= pc.sum(1, keepdims=True)
    lp = h @ P["wp"].T + P["bp"]
    lp -= lp.max(1, keepdims=True)
    pp = np.exp(lp)
    pp /= pp.sum(1, keepdims=True)
    return pc, pp, (flat, seg, lens, x, hp, h, mask)


def predict(P, enc: Encoded, batch=2048):
    pcs, pps = [], []
    for s in range(0, len(enc), batch):
        sl = slice(s, s + batch)
        pc, pp, _ = forward(P, enc.idx[sl], enc.dense[sl], enc.app[sl])
        pcs.append(pc)
        pps.append(pp)
    return np.concatenate(pcs), np.concatenate(pps)
