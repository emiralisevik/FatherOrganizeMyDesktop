"""Writer/reader for the `.fomdm` container (see src/model_format.rs)."""
from __future__ import annotations

import json
import struct
import zlib

import numpy as np


def quantize_rows(a: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """Symmetric int8 quantization with one scale per row (dim 0)."""
    flat = a.reshape(a.shape[0], -1).astype(np.float32)
    scale = np.abs(flat).max(axis=1) / 127.0
    scale[scale == 0] = 1e-8
    q = np.clip(np.round(flat / scale[:, None]), -127, 127).astype(np.int8)
    return q.reshape(a.shape), scale.astype(np.float32)


def dequantize_rows(q: np.ndarray, scale: np.ndarray) -> np.ndarray:
    return (q.reshape(q.shape[0], -1).astype(np.float32) * scale[:, None]).reshape(q.shape)


def write(path: str, header: dict, tensors: list[tuple[str, np.ndarray, str]]) -> int:
    """tensors: (name, array, 'f32' | 'i8'). Returns file size."""
    b = bytearray(b"FOMDMDL1")
    h = json.dumps(header, separators=(",", ":")).encode("utf-8")
    b += struct.pack("<I", len(h)) + h
    b += struct.pack("<I", len(tensors))
    for name, arr, dtype in tensors:
        nb = name.encode("utf-8")
        b += struct.pack("<H", len(nb)) + nb
        b += struct.pack("<BB", 0 if dtype == "f32" else 1, arr.ndim)
        for d in arr.shape:
            b += struct.pack("<I", d)
        if dtype == "f32":
            b += np.ascontiguousarray(arr, dtype="<f4").tobytes()
        else:
            q, s = quantize_rows(arr)
            b += np.ascontiguousarray(s, dtype="<f4").tobytes()
            b += np.ascontiguousarray(q, dtype=np.int8).tobytes()
    b += struct.pack("<I", zlib.crc32(bytes(b)) & 0xFFFFFFFF)
    with open(path, "wb") as f:
        f.write(b)
    return len(b)


def read(path: str) -> tuple[dict, dict[str, np.ndarray]]:
    """Reads a model and returns dequantized float32 tensors."""
    data = open(path, "rb").read()
    assert data[:8] == b"FOMDMDL1", "not a FOMD model"
    body, crc = data[:-4], struct.unpack("<I", data[-4:])[0]
    assert zlib.crc32(body) & 0xFFFFFFFF == crc, "checksum mismatch"
    pos = 8
    (hl,) = struct.unpack_from("<I", body, pos); pos += 4
    header = json.loads(body[pos:pos + hl]); pos += hl
    (n,) = struct.unpack_from("<I", body, pos); pos += 4
    out = {}
    for _ in range(n):
        (nl,) = struct.unpack_from("<H", body, pos); pos += 2
        name = body[pos:pos + nl].decode(); pos += nl
        dtype, nd = struct.unpack_from("<BB", body, pos); pos += 2
        shape = struct.unpack_from("<" + "I" * nd, body, pos); pos += 4 * nd
        count = int(np.prod(shape))
        if dtype == 0:
            arr = np.frombuffer(body, "<f4", count, pos).reshape(shape); pos += 4 * count
        else:
            s = np.frombuffer(body, "<f4", shape[0], pos); pos += 4 * shape[0]
            q = np.frombuffer(body, np.int8, count, pos).reshape(shape); pos += count
            arr = dequantize_rows(q, s)
        out[name] = arr.astype(np.float32)
    return header, out
