"""Inspector CNN in numpy (NCHW). Mirrors src/inspector/model.rs:
4x [conv3x3 stride 2 pad 1 + ReLU] → flatten (C,H,W order) → dense+ReLU → dense → sigmoid.
"""
from __future__ import annotations

import numpy as np

LAYERS = [("c1", 3, 12), ("c2", 12, 24), ("c3", 24, 32), ("c4", 32, 32)]
HIDDEN = 64
OUT = 10
INPUT = (3, 100, 160)


def out_hw(h, w):
    for _ in LAYERS:
        h, w = (h + 2 - 3) // 2 + 1, (w + 2 - 3) // 2 + 1
    return h, w


def init(seed=0):
    rng = np.random.default_rng(seed)
    P = {}
    for name, cin, cout in LAYERS:
        P[name + ".w"] = (rng.standard_normal((cout, cin, 3, 3)) * np.sqrt(2.0 / (cin * 9))).astype(np.float32)
        P[name + ".b"] = np.zeros(cout, np.float32)
    h, w = out_hw(*INPUT[1:])
    flat = LAYERS[-1][2] * h * w
    P["f1.w"] = (rng.standard_normal((HIDDEN, flat)) * np.sqrt(2.0 / flat)).astype(np.float32)
    P["f1.b"] = np.zeros(HIDDEN, np.float32)
    P["f2.w"] = (rng.standard_normal((OUT, HIDDEN)) * np.sqrt(1.0 / HIDDEN)).astype(np.float32)
    P["f2.b"] = np.zeros(OUT, np.float32)
    return P


def conv_fwd(x, w, b, stride=2):
    n, c, h, wd = x.shape
    o = w.shape[0]
    oh, ow = (h + 2 - 3) // stride + 1, (wd + 2 - 3) // stride + 1
    xp = np.pad(x, ((0, 0), (0, 0), (1, 1), (1, 1)))
    out = np.empty((n, o, oh * ow), x.dtype)
    out[:] = b[None, :, None]
    cols = []
    for ky in range(3):
        for kx in range(3):
            xs = xp[:, :, ky:ky + stride * (oh - 1) + 1:stride, kx:kx + stride * (ow - 1) + 1:stride].reshape(n, c, oh * ow)
            cols.append(xs)
            out += np.matmul(w[:, :, ky, kx], xs)
    return out.reshape(n, o, oh, ow), (xp.shape, cols, oh, ow)


def conv_bwd(dout, w, cache, stride=2):
    xshape, cols, oh, ow = cache
    n, o = dout.shape[:2]
    d = dout.reshape(n, o, oh * ow)
    dw = np.zeros_like(w)
    dxp = np.zeros(xshape, dout.dtype)
    k = 0
    for ky in range(3):
        for kx in range(3):
            xs = cols[k]
            dw[:, :, ky, kx] = np.einsum("nop,ncp->oc", d, xs, optimize=True)
            dxs = np.matmul(w[:, :, ky, kx].T, d).reshape(n, -1, oh, ow)
            dxp[:, :, ky:ky + stride * (oh - 1) + 1:stride, kx:kx + stride * (ow - 1) + 1:stride] += dxs
            k += 1
    return dxp[:, :, 1:-1, 1:-1], dw, d.sum((0, 2))


def forward(P, x, train=False):
    """x: N,3,H,W float32 in 0..1. Returns sigmoid outputs (and cache if train)."""
    h = x - 0.5
    caches = []
    for name, _, _ in LAYERS:
        z, c = conv_fwd(h, P[name + ".w"], P[name + ".b"])
        caches.append((c, z))
        h = np.maximum(z, 0)
    n = h.shape[0]
    flat_shape = h.shape
    f = h.reshape(n, -1)
    z1 = f @ P["f1.w"].T + P["f1.b"]
    a1 = np.maximum(z1, 0)
    z2 = a1 @ P["f2.w"].T + P["f2.b"]
    y = 1.0 / (1.0 + np.exp(-z2))
    if not train:
        return y
    return y, (caches, flat_shape, f, z1, a1)


def backward(P, dy_pre, cache):
    """dy_pre: gradient w.r.t. pre-sigmoid logits."""
    caches, flat_shape, f, z1, a1 = cache
    G = {"f2.w": dy_pre.T @ a1, "f2.b": dy_pre.sum(0)}
    da1 = dy_pre @ P["f2.w"]
    dz1 = da1 * (z1 > 0)
    G["f1.w"] = dz1.T @ f
    G["f1.b"] = dz1.sum(0)
    dh = (dz1 @ P["f1.w"]).reshape(flat_shape)
    for (name, _, _), (c, z) in zip(reversed(LAYERS), reversed(caches)):
        dz = dh * (z > 0)
        dh, G[name + ".w"], G[name + ".b"] = conv_bwd(dz, P[name + ".w"], c)
    return G


def to_input(X_uint8_nhwc):
    return (X_uint8_nhwc.astype(np.float32) / 255.0).transpose(0, 3, 1, 2)


def predict(P, X, batch=256):
    out = []
    for s in range(0, len(X), batch):
        out.append(forward(P, to_input(X[s:s + batch])))
    return np.concatenate(out)
