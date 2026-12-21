# Training FOMD's two models

Everything here is development-time only. End users never need Python: the
trained weights are embedded into `fomd.exe` at build time from `models/*.fomdm`.

Requirements: Python 3.10+ with `numpy` and `pillow`. No GPU, no PyTorch, no
internet. Every step is seeded and deterministic.

```
training/
  common/      shared Python twins of the Rust code (features, renderer, criteria, model format)
  organizer/   Model A: dataset (Codex-written), validation, training, evaluation, export
  inspector/   Model B: procedural screenshot generator, training, evaluation, export
```

## Reproduce everything

```powershell
# 0. cross-language test vectors (Rust tests compare against these)
python training/common/make_vectors.py

# 1. Organizer
cd training/organizer
python validate.py data/handwritten.jsonl data/generated.jsonl --out data/dataset.jsonl
python train.py            # ~20 s on a laptop CPU
python export.py           # int8 quantize -> models/organizer.fomdm, threshold calibration, parity.json
python evaluate.py         # -> REPORT.md
cd ../..

# 2. Inspector
cd training/inspector
python generator.py --contexts-train 8000 --contexts-eval 1500   # ~45 s, multiprocess
python train.py --epochs 12                                      # ~18 min, numpy CPU
python export.py           # int8 quantize -> models/inspector.fomdm, parity.json
python evaluate.py         # -> REPORT.md
cd ../..

# 3. Rebuild the app with the new weights and check parity
cargo test
cargo build --release
./target/release/fomd.exe --bench
```

## Organizer (Model A)

* **Data**: `organizer/data/handwritten.jsonl` (rows written directly by Codex)
  and `organizer/data/generated.jsonl` (rows from Codex's seeded generator
  `organizer/data/generate.py`). Schema: [`organizer/SCHEMA.md`](organizer/SCHEMA.md).
  Data card: [`organizer/data/DATA_CARD.md`](organizer/data/DATA_CARD.md).
* **Validation**: `validate.py` enforces the schema rules and assigns
  train/eval splits by hashing the normalized item name, so variants of the
  same app never appear on both sides.
* **Architecture**: fastText-style hashed n-gram embedding bag (32,768 buckets
  × 16 dims) concatenated with 22 dense features (kind, usage buckets,
  recency, 9-bin icon colour histogram, file size), one 64-unit ReLU layer,
  and two heads: 19-way category (softmax masked to the item's family) and
  3-way placement. Chosen because it is the simplest thing that reaches the
  required accuracy. Inference is a few hash lookups and two tiny matmuls.
* **Training**: label-smoothed cross-entropy, lazy (sparse) Adam on the
  embedding table, field dropout (publisher/description/target/etc.) so the
  model copes with missing metadata.
* **Export**: embedding int8 with one scale per row, the rest f32. The
  confidence threshold is calibrated on the eval split (floor 0.5).
  Predictions below it use the conservative rule-based fallback.
* **Report**: [`organizer/REPORT.md`](organizer/REPORT.md).

## Inspector (Model B)

* **Data**: procedurally generated desktops, rendered with the exact
  renderer the app uses. Schema and generator details:
  [`inspector/SCHEMA.md`](inspector/SCHEMA.md).
* **Architecture**: 4 × (3×3 conv, stride 2, ReLU) with 12/24/32/32 channels,
  flatten, 64-unit dense layer, 10 sigmoid outputs (9 criteria + overall).
* **Training**: weighted MSE on all criteria plus a margin ranking loss on
  "overall" for same-desktop preference pairs.
* **Export**: conv and first dense weights int8 per output channel.
* **Report**: [`inspector/REPORT.md`](inspector/REPORT.md).

## Parity guarantees

`cargo test` checks that:

* Rust feature extraction equals Python's on shared vectors (`common/feature_vectors.json`);
* the Rust renderer equals Python's within ±1 per channel (`common/render_vectors.json`);
* Rust Organizer inference reproduces Python's exported probabilities (`organizer/parity.json`);
* Rust Inspector inference reproduces Python's exported scores (`inspector/parity.json`).
