# Inspector evaluation report

model: `inspector.fomdm` v1.0.0, **163 KiB**, 163218 parameters (conv/dense weights int8 per output channel)

eval samples: 3000 (wallpaper families and icon sets **not seen in training**)

approval agreement with analytic ground truth: **0.792** (true approvals 0.45, predicted 0.56; false approvals 0.159, false rejections 0.049)
pairwise preference accuracy (A clearly better than B): **0.868** on 864 pairs
numpy inference: 1.97 ms/image

| criterion | MAE | Pearson r |
|---|---:|---:|
| alignment | 0.093 | 0.761 |
| spacing | 0.099 | 0.700 |
| balance | 0.103 | 0.656 |
| group_separation | 0.211 | 0.594 |
| clutter_density | 0.076 | 0.915 |
| color_consistency | 0.168 | 0.340 |
| empty_space | 0.078 | 0.856 |
| label_readability | 0.077 | 0.947 |
| wallpaper_obstruction | 0.081 | 0.315 |
| overall | 0.094 | 0.783 |

Mean overall score by arrangement style (truth vs Inspector):

| style | truth | inspector | n |
|---|---:|---:|---:|
| tidy_columns | 0.85 | 0.78 | 499 |
| tidy_rows | 0.79 | 0.78 | 466 |
| packed | 0.82 | 0.83 | 122 |
| scatter | 0.46 | 0.47 | 128 |
| jitter | 0.67 | 0.72 | 126 |
| overlap | 0.48 | 0.72 | 112 |
| clump | 0.77 | 0.75 | 133 |
| edges | 0.70 | 0.66 | 131 |
| mixed | 0.74 | 0.75 | 131 |
| spread | 0.53 | 0.62 | 125 |
| blocks | 0.88 | 0.82 | 883 |
| sprawl | 0.76 | 0.71 | 144 |
