# Windows desktop organizer training data

The two UTF-8 JSONL files contain 31,674 synthetic examples for schema v1. Each row describes one desktop item. No desktop was scanned, and no usage data was collected from people.

| Label | Handwritten | Generated | Total |
|---|---:|---:|---:|
| games | 135 | 1580 | 1715 |
| development | 129 | 1580 | 1709 |
| creative | 99 | 1580 | 1679 |
| productivity | 85 | 1580 | 1665 |
| communication | 77 | 1580 | 1657 |
| browsers | 45 | 1580 | 1625 |
| media | 60 | 1580 | 1640 |
| utilities | 92 | 1580 | 1672 |
| system | 71 | 1580 | 1651 |
| misc_app | 70 | 1580 | 1650 |
| documents | 95 | 1580 | 1675 |
| images | 86 | 1580 | 1666 |
| videos | 74 | 1580 | 1654 |
| audio | 74 | 1580 | 1654 |
| archives | 73 | 1580 | 1653 |
| installers | 93 | 1580 | 1673 |
| school | 100 | 1580 | 1680 |
| code_project | 87 | 1580 | 1667 |
| misc_file | 109 | 1580 | 1689 |
| **Total** | **1654** | **30020** | **31674** |

## Construction

- `handwritten.jsonl` contains individually authored examples. I entered names, executable mappings, publishers, destinations and directory listings in compact batches, then expanded shared defaults and formatted records as JSONL. Unavailable metadata is null. The two folders named New folder and the two named stuff illustrate how contents can change the label.
- `generate.py` uses the adjacent handwritten file as a catalog plus additional product records, multilingual vocabulary, file patterns and project layouts. Seed 716205 drives selection, missing metadata, capitalization, typos, truncation, duplicate names, version strings and localized shortcut suffixes. The generator rejects exact matches within and across files after excluding id and source. It shuffles the generated rows before assigning IDs.
- Loose installers use file kind even when their names end in .exe. Executable kind represents runnable applications. School intent takes precedence over document format. Some assignments also have a secondary file label. Ordinary folders use misc_file when their contents lack a stronger theme.
- Most shortcuts and folders are grouped. Most loose files are filed away. Some frequently used apps, shell items and active projects are pinned. Usage is present on 5,847 rows and icon histograms on 1,184. Both are simulated. Histogram bins follow the eight schema hues, then gray.

## Reproduction and checks

Run from the repository root with Python 3 and the standard library.

```powershell
python training/organizer/data/generate.py
python training/organizer/data/check.py training/organizer/data/handwritten.jsonl training/organizer/data/generated.jsonl
```

The repository validator was absent at creation. The fallback checker validates fields, unique IDs, label families, placements, context lengths, extensions, sizes, usage and histograms. Run it with assertions enabled. Both files passed. Two builds on Python 3.14.7 produced the same generated SHA-256 digest `4a100e70edb53a64b967eba28f92794b88f4c83bd8bb93e6c912b23b0b246e09`.

## Limitations and evaluation

- Exact class balance in the generated file overrepresents uncommon categories. English names, mainstream Windows applications and Latin script predominate. Language coverage is uneven.
- Executable paths, publisher strings, product versions, icons, byte sizes and usage are illustrative. They have not been checked against installed binaries. Some synthetic suffixes or version combinations may be unusual. Usage and colors are concentrated on applications, and missingness may itself become a predictive feature.
- Project markers, course codes and extensions can make classification easier than on real desktops. Placement and secondary labels reflect judgment calls. Vague names may be ambiguous even with metadata.
- The files share vocabulary and near-duplicates. Keep related stems together when evaluating, following the schema's normalized-stem split. No split is stored here. Check alias overlap separately when testing generalization to unfamiliar products.
