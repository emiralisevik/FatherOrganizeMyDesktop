# Organizer evaluation report

model: `organizer.fomdm` v1.0.0, **656 KiB** (hashed buckets 32768, dim 16, hidden 64; embedding int8 per-row, rest f32)

Splits are grouped by normalized item name, so eval names never appear in training.

### Eval split (all sources)

rows: 6352
top-1 accuracy: **0.944**
macro-F1: 0.939
top-2 accuracy: 0.971
placement accuracy: 0.961
coverage at threshold 0.5: 0.917, accuracy above threshold: 0.982
numpy batch inference: 2.7 µs/item

| category | precision | recall | F1 | n |
|---|---:|---:|---:|---:|
| games | 0.997 | 0.966 | 0.982 | 385 |
| development | 0.985 | 0.900 | 0.941 | 361 |
| creative | 0.941 | 1.000 | 0.970 | 352 |
| productivity | 0.992 | 0.997 | 0.995 | 374 |
| communication | 0.977 | 0.932 | 0.954 | 367 |
| browsers | 0.946 | 1.000 | 0.972 | 262 |
| media | 0.971 | 1.000 | 0.986 | 306 |
| utilities | 0.994 | 0.912 | 0.951 | 353 |
| system | 0.905 | 1.000 | 0.950 | 315 |
| misc_app | 0.971 | 1.000 | 0.985 | 268 |
| documents | 0.900 | 0.825 | 0.861 | 361 |
| images | 0.963 | 0.932 | 0.947 | 424 |
| videos | 0.950 | 0.921 | 0.935 | 267 |
| audio | 0.958 | 0.974 | 0.966 | 419 |
| archives | 0.950 | 0.923 | 0.936 | 391 |
| installers | 0.963 | 0.987 | 0.975 | 318 |
| school | 0.759 | 0.908 | 0.827 | 315 |
| code_project | 0.929 | 0.947 | 0.938 | 358 |
| misc_file | 0.822 | 0.712 | 0.763 | 156 |

most common confusions (true → predicted):

- documents → school: 51
- communication → system: 24
- archives → school: 22
- utilities → creative: 21
- school → documents: 20
- development → browsers: 14
- images → misc_file: 13
- misc_file → archives: 10

sample errors:

- `retroarch.exe`: games → development (0.31)
- `Microsoft SQL Server Profiler`: development → browsers (0.28)
- `Brackets`: development → media (0.37)
- `Windows Live Mail`: communication → system (0.75)
- `procexp64.exe`: utilities → system (0.35)
- `SpaceSniffer.exe`: utilities → creative (0.24)
- `flight confirmation.pdf`: documents → school (0.49)
- `quote rev B.docx`: documents → school (0.31)
- `Report Q3.pptx`: documents → school (0.53)
- `Return label (1).pdf`: documents → school (0.42)
- `background 4k.webp`: images → school (0.44)
- `icon.ico`: images → code_project (0.28)

### Eval split, Codex hand-written rows only

rows: 352
top-1 accuracy: **0.869**
macro-F1: 0.868
top-2 accuracy: 0.909
placement accuracy: 0.994
coverage at threshold 0.5: 0.866, accuracy above threshold: 0.941
numpy batch inference: 3.3 µs/item

| category | precision | recall | F1 | n |
|---|---:|---:|---:|---:|
| games | 1.000 | 0.971 | 0.986 | 35 |
| development | 0.963 | 0.929 | 0.945 | 28 |
| creative | 0.957 | 1.000 | 0.978 | 22 |
| productivity | 1.000 | 1.000 | 1.000 | 19 |
| communication | 1.000 | 0.933 | 0.966 | 15 |
| browsers | 0.833 | 1.000 | 0.909 | 5 |
| media | 0.923 | 1.000 | 0.960 | 12 |
| utilities | 1.000 | 0.889 | 0.941 | 18 |
| system | 0.867 | 1.000 | 0.929 | 13 |
| misc_app | 1.000 | 1.000 | 1.000 | 10 |
| documents | 0.706 | 0.750 | 0.727 | 16 |
| images | 0.773 | 0.773 | 0.773 | 22 |
| videos | 0.857 | 0.750 | 0.800 | 16 |
| audio | 0.786 | 0.846 | 0.815 | 13 |
| archives | 0.810 | 0.810 | 0.810 | 21 |
| installers | 0.950 | 0.950 | 0.950 | 20 |
| school | 0.722 | 0.963 | 0.825 | 27 |
| code_project | 0.684 | 0.765 | 0.722 | 17 |
| misc_file | 0.667 | 0.348 | 0.457 | 23 |

most common confusions (true → predicted):

- documents → school: 4
- misc_file → archives: 3
- misc_file → code_project: 3
- misc_file → documents: 3
- images → misc_file: 2
- videos → images: 2
- archives → school: 2
- misc_file → videos: 2

sample errors:

- `retroarch.exe`: games → development (0.31)
- `Microsoft SQL Server Profiler`: development → browsers (0.28)
- `Brackets`: development → media (0.37)
- `Windows Live Mail`: communication → system (0.75)
- `procexp64.exe`: utilities → system (0.35)
- `SpaceSniffer.exe`: utilities → creative (0.24)
- `flight confirmation.pdf`: documents → school (0.49)
- `quote rev B.docx`: documents → school (0.31)
- `Report Q3.pptx`: documents → school (0.53)
- `Return label (1).pdf`: documents → school (0.42)
- `background 4k.webp`: images → school (0.44)
- `icon.ico`: images → code_project (0.28)
