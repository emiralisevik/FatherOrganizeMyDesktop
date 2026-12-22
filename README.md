<p align="center">
  <img src="assets/gifs/banner.gif" alt="FatherOrganizeMyDesktop banner: pixel-art conductor Maestro Grumbleton waving his baton" width="840">
</p>

<p align="center">
  <b>Your desktop has been neglected long enough.</b><br>
  A one-click Windows desktop organizer with two tiny, locally trained machine-learning models.<br>
  Unhinged branding. Reliable engineering. MIT licensed.
</p>

---

<table>
<tr>
<td width="58%" valign="middle">

### What it is

**FOMD** is a small native Windows utility (Rust + Win32, no Electron, no runtime) that organizes your whole desktop with one click, then makes you **approve** the result before anything is final.

Under the hood it runs two models, both small enough to ship inside the exe:

* **The Organizer** works out what every shortcut, file and folder *is*.
* **The Inspector** is an insufferably strict reviewer that rejects layouts it considers sloppy.

Everything runs offline. No accounts, no telemetry, no background service, no cloud AI. You only notice the ML when the Inspector gets judgmental.

</td>
<td width="42%" align="center" valign="middle">
<img src="assets/gifs/screaming.gif" alt="Maestro Grumbleton shouting TEMPO at a beige CRT full of messy icons" width="340">
</td>
</tr>
</table>

<table>
<tr>
<td width="42%" align="center" valign="middle">
<img src="assets/gifs/conducting.gif" alt="Maestro Grumbleton doing an absurd one-legged conducting spin" width="340">
</td>
<td width="58%" valign="middle">

### Three modes

| Mode | What happens |
|---|---|
| **Shortcuts** | Shortcuts are packed into a few compact, Fences-style blocks (Games, Creative, Utilities…) in the top-left corner. One-icon sections are merged into *Other*. Files stay exactly where they are. |
| **Folders** | Loose files go into descriptive folders (`Pictures`, `Screenshots`, `PDFs`, `School`, `Installers`, `Code Projects`…). Empty categories get no folder. Existing folders are preserved. |
| **F.E.A.O.** | *$$$$ Everything And Organize.* All of the above, plus broken and duplicate shortcuts are **staged** (not deleted), folders are grouped, and clutter is consolidated. |

Grouping: **By purpose**, **By usage** (when Windows' own usage data is reliable), **By color** (dominant icon hue), or **Automatic**.

</td>
</tr>
</table>

<table>
<tr>
<td width="58%" valign="middle">

### The self-review loop

The Organizer never shows you its first draft:

1. Snapshot the desktop (paths + icon positions).
2. Classify every item.
3. Generate a candidate layout.
4. Render a preview *without touching the desktop*.
5. The Inspector scores it on alignment, spacing, balance, group separation, clutter, colour consistency, empty space, label readability and wallpaper obstruction. Hard geometry checks (overlaps, off-screen, under the taskbar) run alongside.
6. Rejected? The status line reads **"Not quite my tempo."** and the Inspector's reason codes become concrete layout changes (wider gaps, other anchor, colour sort, avoid the wallpaper's subject…). Each retry is deterministic and different, never a random reroll.

Up to three attempts. If all fail, you get the best *safe* one with **"I've seen worse."** If nothing is safe, nothing is touched.

</td>
<td width="42%" align="center" valign="middle">
<img src="assets/gifs/inspecting.gif" alt="Maestro Grumbleton inspecting icons through a monocle and raising a 3/10 then 7.5/10 scorecard" width="340">
</td>
</tr>
</table>

<table>
<tr>
<td width="42%" align="center" valign="middle">
<img src="assets/gifs/approved.gif" alt="Maestro Grumbleton giving a reluctant thumbs-up saying I've seen worse" width="340">
</td>
<td width="58%" valign="middle">

### Your real desktop is the preview

The arrangement is applied to the actual desktop, temporarily. Then a classic Windows task dialog asks:

* **Looks good enough.** Commit files and icon positions, and keep an undo snapshot.
* **Nope. Do it again.** Restore the original, then try a different strategy with adjusted grouping weights. It won't repeat an arrangement you already rejected.
* **Nope. Fuk off.** Restore everything exactly: file locations, shortcut locations and icon positions.

Closing the window, logging off or shutting down without accepting also restores the original.

</td>
</tr>
</table>

<table>
<tr>
<td width="58%" valign="middle">

### Recovery guarantees

Data integrity beats everything else, including the jokes.

* Every operation goes into an on-disk **journal** *before* it runs and is marked done *after*. Journal writes are atomic (temp file, flush, rename).
* Moves use `MoveFileExW` **without** `REPLACE_EXISTING`: the OS itself refuses to overwrite.
* Nothing is ever permanently deleted. Broken/duplicate shortcuts are staged, then sent to the **Recycle Bin** only after you accept. If a drive has no Recycle Bin, they stay in the staging folder.
* Locked or protected files are skipped. Any other error stops the run and **rolls back** what was done.
* Symlinks and junctions are never followed or moved. The shared Public desktop is never modified.
* Crash, kill or power loss mid-preview: the next launch finds the journal and **restores the original desktop automatically**.
* If another program changed something meanwhile, nothing is overwritten. Both versions are kept (`report (FOMD restored).pdf`).
* Only empty folders that FOMD created are removed on rollback.
* **Restore…** undoes the last accepted arrangement.

</td>
<td width="42%" align="center" valign="middle">
<img src="assets/gifs/rollback.gif" alt="Maestro Grumbleton yanking a tablecloth so every icon flies back to its original spot" width="340">
</td>
</tr>
</table>

---

## The two models

### Model A: the Organizer

A fastText-style classifier: hashed character-trigram and token features from the shortcut name, executable, target path, publisher, description, file extension and folder contents, plus usage buckets and a 9-bin icon colour histogram. These feed one hidden layer and two heads: **category** (10 app categories, 9 file categories) and **placement** (pin / group / file away). It outputs the category, confidence, secondary categories, suggested group and placement.

Low-confidence predictions fall back to a **conservative, explicitly labelled rule-based classifier**. An unsure file is left where it is rather than filed somewhere silly.

**Evidence beats guessing.** Before the model's answer is used, FOMD checks for hard evidence, which overrules it:

* **Where a shortcut points:** `steam://rungameid/…`, `com.epicgames.launcher://apps/…`, `steamapps\common`, `Epic Games`, `Riot Games`, `XboxGames`, GOG, EA, Ubisoft, itch, and Store games resolved through `shell:AppsFolder`.
* **What sits next to the exe:** `UnityPlayer.dll`, `GameAssembly.dll`, `steam_api64.dll`, EOS SDK, Unreal `Engine\Binaries`, GameMaker `data.win`, Godot `.pck` and others. Electron/CEF apps (Discord clients, Spotify, VPN apps) also ship `.pak` files and are recognised and *excluded*, so they aren't called games.
* **What's inside a folder:** up to 3 levels and 2,000 entries are read (names only, never contents; `node_modules`, `.git` and `target` are skipped). Project markers such as `.git`, `Cargo.toml` and `package.json` mean *code project*. 60 %+ of one file type means that type. Anything else stays a plain folder.
* **Known launchers and tools:** mod launchers (Bloxstrap/Fishstrap, Lunar, Prism, CurseForge…) count as *games*. GPU and peripheral suites (NVIDIA App, Adrenalin, iCUE…) count as *utilities*.

The scan shows its reasoning (`StrongEvidence` plus the reason) when you run `fomd.exe --scan`.

Training data was written by **Codex** (1,654 hand-written rows plus a seeded generator Codex wrote for 30,020 more), validated against [`training/organizer/SCHEMA.md`](training/organizer/SCHEMA.md). Train/eval splits are grouped by app name, so evaluation uses names the model never saw.

### Model B: the Inspector

A small quantized CNN (4 strided 3×3 conv layers + 2 dense layers) that looks at a 160×100 rendering of the proposed desktop: wallpaper, icons, labels and taskbar. **No screen capture**, so no other windows can ever leak in. It is trained exclusively on procedurally generated desktops (12 resolutions, DPI 100–200%, 3–200 icons, wallpapers with and without a "subject", deliberate defects) with **different wallpaper families and icon sets in the eval split**, plus same-desktop preference pairs. Details: [`training/inspector/SCHEMA.md`](training/inspector/SCHEMA.md).

The Inspector only judges. It cannot touch the filesystem.

| | Organizer | Inspector |
|---|---|---|
| Architecture | hashed n-gram embedding bag (32,768 × 16) + 64-unit MLP, 2 heads | 4× strided 3×3 conv (12/24/32/32) + 64-unit dense, 10 sigmoid outputs |
| Parameters / file size | 526k / **656 KiB** (embedding int8 per row) | 163k / **163 KiB** (int8 per output channel) |
| Eval set | 6,352 rows, item names never seen in training | 3,000 desktops, wallpaper families and icon sets never seen in training |
| Headline result | **94.4 %** top-1 (97.1 % top-2), macro-F1 0.939 | **86.8 %** pairwise preference accuracy, overall-score MAE 0.094 |
| Harder slice | Codex hand-written rows only: **86.9 %** top-1 | approval agreement with ground truth (CNN alone): **79.2 %**, too lenient: 15.9 % false approvals. Compact block layouts score 0.88, whole-width sprawl 0.76 |
| Confidence handling | threshold 0.5 covers 91.7 % of items at 98.2 % accuracy; the rest go to rules | scores blended 50/50 with the exact-geometry analytic scorer at runtime |
| Rust inference | **10.0 µs** per item | **3.62 ms** per candidate (render + CNN + analytic + geometry, 60 icons) |
| Training time (CPU, numpy) | 16 s | data 40 s + training ~18 min |

Honest caveats, from the reports:

* The Organizer most often confuses **documents ↔ school** (e.g. `quote rev B.docx` → school). In practice that means a document lands in `School` instead of `Documents`, which **Nope. Do it again.** or **Restore…** fixes.
* At 160×100 the Inspector **cannot see stacked icons** (overlap layouts score 0.72 vs 0.47 truth). That is exactly why the mandatory geometry checks exist and why its scores are blended with the exact-geometry scorer. Overlaps can never be approved.
* Full reports: [organizer](training/organizer/REPORT.md) · [inspector](training/inspector/REPORT.md).

## Measured resource usage

Measured on the development machine (Windows 11 24H2, 12 logical cores) with `fomd.exe --bench` and the release build. These are real measurements; your numbers will vary.

| What | Measured |
|---|---|
| `fomd.exe` release size (both models embedded) | **2.3 MiB** (2,460,672 bytes, includes icon and sprites) |
| Window visible after launch | **96–178 ms** (3 runs) |
| Idle memory (GUI open, models not loaded) | **15.9–17.6 MB** working set, **2.3 MB** private bytes |
| Idle CPU | **0 ms** of CPU time over 5 s |
| Model load (lazy, only on *Organize*) | Organizer 4.0 ms, Inspector 1.3 ms |
| Peak working set with both models loaded (`--bench`) | **11.5 MB** |
| Scan + metadata of a real 34-item desktop | 468–505 ms warm, 1.6 s cold (Shell icon/version lookups dominate) |
| Classify those 34 items | **4.0 ms** |
| Working set during a desktop scan (Shell COM loaded) | 37.5 MB |
| Background services / telemetry / network | none / none / none |

## The window

<p align="center"><img src="docs/screenshot-main.png" alt="FOMD main window: blue gradient header with a small pixel-art Maestro Grumbleton, three mode radio buttons, Group by dropdown, Restore and Organize buttons" width="420"></p>

Grumbleton stands in the header. He conducts while FOMD works, screams when the Inspector rejects a layout, and gives a grudging thumbs-up when it passes. The app icon is his head at full fury.

## Install

Download `fomd.exe` from the latest GitHub Actions artifact or release and run it. No installer, no admin rights, nothing to configure. It is a single exe with both models inside.

Requirements: Windows 10 or 11, x64.

## Build

```powershell
# Rust stable (MSVC toolchain)
cargo build --release
.\target\release\fomd.exe
```

Read-only command-line switches:

| Switch | Does |
|---|---|
| `--version` | version, and whether each model is embedded or using its fallback |
| `--scan` | classifies your current desktop and writes a report. Changes nothing |
| `--bench` | model load / inference timing and memory |
| `--recover` | runs crash recovery and exits |

Set `FOMD_DEBUG=1` to dump every candidate the Inspector saw to `%LOCALAPPDATA%\FOMD\logs\previews`.

### Tests

```powershell
cargo test
```

The tests cover classification, unknown apps, layout validation, naming conflicts, duplicate and broken shortcuts, filesystem failures (sharing violations, disk full), rollback, interrupted transactions, a crash between a rename and its journal write, undo after acceptance, Inspector rejection/retry, all three attempts failing, no safe candidate, Unicode paths, empty desktops, a 460-item desktop, auto-arrange, Explorer being unavailable, and Python/Rust parity for features, rendering and both models. **Every destructive test runs in a temporary directory against a mocked desktop view.** None of them can reach your real desktop.

### Training

Python 3.10+ with `numpy` and `pillow` only. See [`training/README.md`](training/README.md) for the reproducible pipeline (validate → train → evaluate → quantize/export). Evaluation reports: [`training/organizer/REPORT.md`](training/organizer/REPORT.md), [`training/inspector/REPORT.md`](training/inspector/REPORT.md).

## Windows compatibility notes

* Desktop paths come from `SHGetKnownFolderPath`, so OneDrive and folder redirection just work. Public desktop items are positioned but never moved.
* Icon positions use the documented Shell path (`IShellWindows` → `IShellBrowser` → `IFolderView2`). No Explorer injection, no undocumented ListView messages, no elevation.
* Per-monitor DPI v2, multiple monitors, any icon size or spacing. Placements snap to Explorer's own grid.
* **Auto arrange** prevents custom positions. FOMD asks whether to turn it off for the preview, and switches it back on if you cancel. If you decline, files are still organized but icons are left to Windows.
* If desktop icons are hidden, FOMD says so. If Explorer restarts mid-run, it retries.
* Long and Unicode paths are supported (manifest `longPathAware`, wide APIs throughout).

## Credits

Maestro Grumbleton, the strict conductor in the GIFs, is an original pixel-art character drawn procedurally by Codex for this project (sources in [`assets/gifs/src`](assets/gifs/src)). He is not based on any real person or film character.

## License

MIT. See [LICENSE](LICENSE).
