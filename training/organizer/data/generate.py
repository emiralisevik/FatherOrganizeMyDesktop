"""Rebuild generated.jsonl with Python 3.9+ and the adjacent handwritten vocabulary."""
import json
import random
import re
from collections import defaultdict
from datetime import date, timedelta
from pathlib import Path

ROOT = Path(__file__).resolve().parent
SEED = 716205
PER_LABEL = 1580
APPS = "games development creative productivity communication browsers media utilities system misc_app".split()
FILES = "documents images videos audio archives installers school code_project misc_file".split()

# Supplement the hand-entered catalog with common aliases and portable programs.
# Each record is label | display | executable | publisher | file description | hue bin.
PRODUCTS = """games|Steam Client|steam.exe|Valve|Steam Client Bootstrapper|5
games|Hollow Knight|hollow_knight.exe|Team Cherry|Hollow Knight|8
games|Stardew Valley|Stardew Valley.exe|ConcernedApe|Stardew Valley|3
games|Roblox|RobloxPlayerBeta.exe|Roblox Corporation|Roblox Player|8
games|Minecraft|MinecraftLauncher.exe|Microsoft Corporation|Minecraft Launcher|3
development|VS Code|Code.exe|Microsoft Corporation|Visual Studio Code|5
development|Sublime Text 4|sublime_text.exe|Sublime HQ Pty Ltd|Sublime Text|1
development|GitHub|GitHubDesktop.exe|GitHub, Inc.|GitHub Desktop|6
development|Godot|Godot.exe|Godot Engine|Godot Engine|5
creative|PS|Photoshop.exe|Adobe Inc.|Adobe Photoshop|5
creative|Photoshop|Photoshop.exe|Adobe Inc.|Adobe Photoshop|5
creative|OBS|obs64.exe|OBS Project|OBS Studio|8
creative|Audacity|audacity.exe|Audacity Team|Audacity|5
creative|DaVinci|Resolve.exe|Blackmagic Design|DaVinci Resolve|
creative|Krita|krita.exe|KDE e.V.|Krita|
productivity|MS Word|WINWORD.EXE|Microsoft Corporation|Microsoft Word|5
productivity|MS Excel|EXCEL.EXE|Microsoft Corporation|Microsoft Excel|3
productivity|Adobe Reader|AcroRd32.exe|Adobe Inc.|Adobe Acrobat Reader|0
productivity|Obsidian|Obsidian.exe|Dynalist Inc.|Obsidian|6
productivity|Evernote|Evernote.exe|Evernote Corporation|Evernote|3
communication|Teams|ms-teams.exe|Microsoft Corporation|Microsoft Teams|6
communication|Zoom|Zoom.exe|Zoom Video Communications, Inc.|Zoom Meetings|5
communication|Thunderbird|thunderbird.exe|Mozilla Corporation|Mozilla Thunderbird|5
communication|Signal Desktop|Signal.exe|Signal Messenger, LLC|Signal|5
browsers|Chrome|chrome.exe|Google LLC|Google Chrome|
browsers|Edge|msedge.exe|Microsoft Corporation|Microsoft Edge|4
browsers|Firefox|firefox.exe|Mozilla Corporation|Firefox|
browsers|Opera|opera.exe|Opera Norway AS|Opera Internet Browser|0
browsers|Brave Browser|brave.exe|Brave Software, Inc.|Brave Browser|0
media|VLC|vlc.exe|VideoLAN|VLC media player|1
media|AIMP|AIMP.exe|AIMP DevTeam|AIMP|1
media|Plex|Plex.exe|Plex, Inc.|Plex|1
utilities|7zip|7zFM.exe|Igor Pavlov|7-Zip File Manager|8
utilities|TeamViewer|TeamViewer.exe|TeamViewer GmbH|TeamViewer|5
utilities|AnyDesk|AnyDesk.exe|AnyDesk Software GmbH|AnyDesk|0
utilities|WinZip|winzip64.exe|Corel Corporation|WinZip|5
system|Taskmgr|Taskmgr.exe|Microsoft Corporation|Task Manager|5
system|Config système|msconfig.exe|Microsoft Corporation|System Configuration|
system|Denetim Masası|control.exe|Microsoft Corporation|Control Panel|5
misc_app|Earth Pro|googleearth.exe|Google LLC|Google Earth Pro|5
misc_app|Kindle for PC|Kindle.exe|Amazon|Kindle|5
misc_app|Logitech Options|LogiOptions.exe|Logitech|Logitech Options|4"""

# Compatible filenames, translations and extensions stay together.
LOOSE = {
    "documents": [
        ("Expenses|Activity report|Invoices|Finances|Bütçe|予算|Бюджет|Bilan|Gastos|📈 Budget", "xlsx ods csv xls"),
        ("Meeting notes|Travel plans|To do|minutes|Reçu|Protokoll|Résumé|Счёт|メモ|İzin formu|报告|งาน|دفتر", "docx pdf odt txt rtf"),
        ("Conference|Quarterly review|Kickoff|Sunum|発表|Презентация", "pptx odp pdf")],
    "images": [
        ("Screenshot|Capture|Snip|Photo|IMG|DSC|Скриншот|スクリーンショット|Ekran görüntüsü|Captura|📸|截图", "png jpg webp jpeg"),
        ("Concept|Fan art|logo|thumbnail|portrait|背景|Çizim|эскиз", "psd png kra xcf svg")],
    "videos": [
        ("Clip|Replay|Screen Recording|VID|Gameplay|Tutorial|Match|MOV|Видео|録画|Kayit|Vídeo|🎥", "mp4 mkv mov webm avi"),
        ("Export|Footage|B roll|final edit|camera|Montage|旅行|Съёмка", "mov mp4 m4v mts")],
    "audio": [
        ("Mic|Recording|Voice Note|Звук|Intervista|録音|Ses Kaydı|Notas de voz|Interview|Podcast", "m4a mp3 wav opus ogg"),
        ("Demo|Song idea|beat|loop|drums|Müzik|Musique|песня|音楽|🎧", "flac wav mp3 aiff")],
    "archives": [
        ("backup|logs|archive|Assets|source|Docs|Old Desktop|Dump|Yedek|Архив|保存|Sauvegarde|Respaldo|📦", "zip rar 7z tar.gz tar.xz tgz"),
        ("Attachments|OneDrive|Takeout|drive-download|Photos|打包", "zip 7z")],
    "school": [
        ("Prelab|lab worksheet|Homework|Midterm|Final exam review|Lesson|Class notes|Quiz|Problem set|Lecture|Ödev|Hausaufgaben|Экзамен|宿題|Devoir|Tarea|作业|📚 Revision", "docx pdf txt odt pptx"),
        ("Term paper|Thesis|Essay|Assigment|Coursework|Research paper|学位論文|Курсовая", "docx odt pdf tex")],
    "code_project": [
        ("main|server|client|index|test|render|app|parser|utils|script|config|worker|demo|проект|örnek|試作", "py js ts cs rs go cpp java lua rb"),
        ("setup_dev|copy_files|run_local|start|export_data|build|check|bootstrap", "sh bat ps1 py")],
    "misc_file": [
        ("dump|old|data|debug|trace|autosave|cache|temp|Untitled|asdf|New file|x|Copy|不明|прочее|şeyler", "dat bin tmp bak log part db"),
        ("prefs|state|custom|settings|profile|config", "ini cfg xml json")],
}
FOLDERS = {
    "documents": ("Work|Accounts|Finance|Scans|契約書|Документы|Rapports|Receipts", "pdf docx odt xlsx"),
    "images": ("Pictures|Screenshots|Photos|素材|Картинки|Fotoğraflar|Wallpaper", "jpg png heic webp"),
    "videos": ("Footage|OBS|Captures|Edits|Movies|動画|Klipler|Записи", "mp4 mkv mov"),
    "audio": ("Albums|Music|Samples|Demos|Música|Музыка|音楽|Loops", "wav flac mp3"),
    "school": ("Semester|Classes|School|Uni|Homework|Dersler|授業|Учеба", "pdf pptx docx"),
    "archives": ("Old backups|Zip files|Archives|Arşiv|圧縮|Архивы", "zip rar 7z"),
    "installers": ("Software|Installers|Setup|Apps|Kurulum|Установщики|インストーラ", "msi exe msix"),
    "misc_file": ("Other|New folder|Stuff|temp|Desktop|old|Random|sort me|💾|Misc|Новая папка|新しいフォルダー|Yeni klasör", "dat txt png zip ini pdf"),
}
PROJECT_NAMES = "web-portal|sandbox|new-project|task_tracker|project|test|demo|practice|prototype|workshop|chat-app|editor|hello-world|dev|client|backend|frontend|deneme|проект|テスト|新建文件夹|New folder".split("|")
SUBJECTS = "BIO CHEM MATH CS ENG HIST ECON PHYS STAT ART PSY Calc Spanish Geography".split()
SUFFIXES = [" - Shortcut", " - Shortcut", " (2)", " (3)", " - Copy", " - Kısayol",
            " - Ярлык", " - ショートカット", " - Verknüpfung", " - Raccourci", " - Acceso directo"]
PORTABLE = set("putty rufus keepassxc vlc mpv retroarch dolphin pcsx2-qt cpu-z gpu-z procexp64 obs64 code blender everything 7zfm firefoxportable godot notepad++ sumatrapdf krita".split())
BINS = {"discord": 5, "steam": 5, "spotify": 3, "code": 5, "excel": 3, "winword": 5,
        "powerpnt": 0, "telegram": 5, "whatsapp": 3, "blender": 1, "vlc": 1, "obs64": 8,
        "notion": 8, "zoom": 5, "photoshop": 5, "afterfx": 6, "illustrator": 1,
        "acrobat": 0, "outlook": 5, "msedge": 4, "idea64": 8, "steamwebhelper": 5}
SIZES = {"documents": (11, 23), "images": (15, 25), "videos": (20, 33), "audio": (16, 27),
         "archives": (15, 32), "installers": (17, 30), "school": (12, 24),
         "code_project": (6, 16), "misc_file": (4, 23)}
R = random.Random(SEED)


def chance(prob):
    return R.random() < prob


def catalog():
    pools = defaultdict(list)
    with (ROOT / "handwritten.jsonl").open(encoding="utf-8") as f:
        for line in f:
            item = json.loads(line)
            pools[item["label"]].append(item)
    for record in PRODUCTS.splitlines():
        label, name, exe, pub, desc, hue = record.split("|")
        pools[label].append(dict(kind="shortcut", name=name, exe=exe, publisher=pub,
                                 description=desc, hue=hue))
    return pools


def histogram(base, exe):
    if chance(.53):
        return None
    raw = base.get("icon_colors")
    hue = int(base["hue"]) if base.get("hue") else BINS.get(exe.lower()[:-4])
    if raw is None:
        if hue is None:
            return None
        raw = [0.] * 9
        raw[hue] = R.uniform(.48, .82)
        raw[8] += 1 - raw[hue]
    weights = [n * R.uniform(.82, 1.18) + R.uniform(0, .009) for n in raw]
    return [round(w / sum(weights), 5) for w in weights]


def noise(name):
    u = R.random()
    if u < .07:
        return name.lower()
    if u < .1:
        return name.upper()
    if u < .13 and len(name) > 5:
        i = R.randrange(1, len(name)-2)
        return name[:i] + name[i+1] + name[i] + name[i+2:]
    if u < .18 and len(name) > 11:
        return name[:R.randint(7, len(name)-2)].rstrip() + "…"
    if u < .205:
        return "".join(c.upper() if chance(.4) else c.lower() for c in name)
    return name


def application(label, pools):
    base = R.choice(pools[label])
    kind, name = base["kind"], base["name"]
    row = dict(kind=kind, name=name, placement="group", secondary=base.get("secondary", []))
    if kind == "virtual":
        if name not in ("Network", "Control Panel", "User's Files") and chance(.88):
            row["placement"] = "pin"
    elif kind == "url":
        stem = noise(name[:-4])
        row.update(name=stem + (R.choice(SUFFIXES) if chance(.32) else "") + ".url",
                   extension="url", target=base["target"], size_bytes=R.randint(80, 540))
    else:
        exe = base["exe"]
        row["icon_colors"] = histogram(base, exe)
        if kind == "executable" or (exe.lower()[:-4] in PORTABLE and chance(.19)):
            row.update(kind="executable", name=exe, extension="exe", size_bytes=int(2**R.uniform(17, 28)))
        else:
            name = noise(name)
            if label == "browsers" and chance(.24):
                name += R.choice([" - Work", " - Personal", " - School", " - Profile 1", " - Home"])
            elif label in ("development", "creative", "utilities") and chance(.14) and not re.search(r"\d", name):
                name += R.choice([" x64", " (64-bit)", " 2024", " 2023", " v2.1", " (x86)"])
            if chance(.31) and not name.endswith(("Shortcut", "(2)")):
                name += R.choice(SUFFIXES)
            row["name"] = name
            if chance(.78):
                row["target"] = base.get("target")
        missing = kind == "shortcut" and chance(.13)
        row.update(exe=None if missing and not row.get("target") else exe,
                   publisher=None if missing or chance(.17) else base.get("publisher"),
                   description=None if missing or chance(.14) else base.get("description"))
    if chance(.26):
        count = min(3200, int(R.paretovariate(.65) * 6) - 5)
        days = min(700, int(R.expovariate(.45 if count > 80 else .036)))
        row["usage"] = {"run_count": count, "last_used_days": days if chance(.94) else None}
        if count > 80 and days < 5 and chance(.87):
            row["placement"] = "pin"
    if chance(.09):
        row["folder_context"] = R.sample(["Documents", "Photos", "Work", "New folder", "Games",
                                         "Downloads", "Projects", "School", "Temp"], R.randint(1, 4))
    return row


def date_tag():
    day = date(2018, 1, 1) + timedelta(days=R.randrange(3100))
    return day.strftime(R.choice(["%Y-%m-%d", "%Y%m%d", "%d.%m.%Y", "%Y-%m", "%Y"]))


def suffix():
    return R.choice([" (" + str(R.randint(1, 9)) + ")", " - Copy", "_copy", " (2)", " - Kopie", ""])


def tagged(stem):
    return noise(stem) + R.choice([" ", "-", "_"]) + R.choice(
        [date_tag(), str(R.randint(1, 45)), str(R.randint(1, 9999)).zfill(4),
         f"v{R.randint(1, 9)}", str(R.randint(2019, 2026))])


def folder(label, pools):
    if label == "code_project":
        seed = R.choice([v for v in pools[label] if v["kind"] == "folder"])
        name = R.choice(PROJECT_NAMES) if chance(.73) else seed["name"]
        ctx = list(seed["folder_context"])
        for extra in R.sample([".git", "README.md", ".gitignore", ".vscode", "LICENSE", "docs", "tests"], R.randint(0, 3)):
            if extra not in ctx:
                ctx.append(extra)
        R.shuffle(ctx)
        if chance(.18):
            ctx = ctx[:R.randint(1, 2)]
        name = tagged(name) if chance(.42) else noise(name) + R.choice(["", "-main", "-dev", " (2)", "-master"])
    else:
        stems, extensions = FOLDERS[label]
        name = R.choice(stems.split("|"))
        name = tagged(name) if chance(.52) else noise(name) + suffix()
        ctx = []
        if label == "misc_file":
            ctx = R.sample(["stuff", "notes.txt", "photo.jpg", "Work", "Downloads", "2022",
                            "Games", "School", "New folder", "readme.md", "file.zip"], R.randint(0, 6))
        elif label == "installers":
            ctx = R.sample([v["name"] for v in pools[label] if v["kind"] == "file"], R.randint(1, 6))
        else:
            stems, _ = R.choice(LOOSE[label])
            stem = R.choice(stems.split("|"))
            ctx = [f"{stem}_{i:03d}.{R.choice(extensions.split())}" for i in range(1, R.randint(2, 8))]
        if chance(.17):
            ctx = []
    return dict(kind="folder", name=name, folder_context=ctx,
                placement="pin" if label == "code_project" and chance(.1) else "group")


def installer(pools):
    meta = {}
    if chance(.52):
        base = R.choice([v for v in pools["installers"] if v["kind"] == "file"])
        stem, ext = base["name"].rsplit(".", 1)
        meta.update(publisher=base["publisher"], description=base["description"])
        name = stem + suffix() + "." + ext
    else:
        label = R.choice(["development", "utilities", "browsers", "communication", "media", "productivity", "creative"])
        base = R.choice([v for v in pools[label] if v["kind"] == "shortcut" and v.get("publisher")])
        product = base.get("description") or base["name"]
        stem = re.sub(r"[^a-zA-Z0-9.-]", "", product)
        version = f"{R.randint(1, 29)}.{R.randint(0, 15)}.{R.randint(0, 99)}"
        name = stem + R.choice(["Setup", "Installer", "-setup-", "_Setup_", "-win64-", "Setup-"])
        if name.endswith(("-", "_")) or chance(.25):
            name += version
        name += R.choice(["", "", "-x64", "_x86", "-win"]) + R.choice([".exe", ".exe", ".msi"])
        if name.endswith(".exe") and chance(.6):
            meta.update(publisher=base["publisher"], description=product + " Setup")
    if chance(.09):
        name = name.lower()
    if name.lower().endswith(".exe"):
        meta["exe"] = name
    return name, meta


def loose(label, pools):
    meta = {}
    if label == "installers":
        name, meta = installer(pools)
    elif chance(.31):
        base = R.choice([v for v in pools[label] if v["kind"] == "file" and "." in v["name"][1:]])
        stem, ext = base["name"].rsplit(".", 1)
        if stem.endswith(".tar"):
            stem, ext = stem[:-4], "tar." + ext
        elif ext in ("crdownload", "part") and "." in stem:
            stem, inner = stem.rsplit(".", 1)
            ext = inner + "." + ext
        name = noise(stem) + (suffix() if chance(.65) else "") + "." + ext
        meta["secondary"] = base["secondary"]
    else:
        stems, extensions = R.choice(LOOSE[label])
        stem = R.choice(stems.split("|"))
        ext = R.choice(extensions.split())
        if label == "school":
            if not stem.isascii() or stem in ("Hausaufgaben", "Devoir", "Tarea"):
                stem = tagged(stem)
            else:
                subject = R.choice(SUBJECTS)
                if subject.isupper():
                    subject += f" {R.randint(1,4)}0{R.randint(1,9)}"
                stem = subject + " " + noise(stem)
                stem += R.choice([" final", " draft", " v2", " " + str(R.randint(1, 15)), " - revised"])
            if chance(.53):
                meta["secondary"] = ["documents"]
        elif label == "code_project":
            stem = noise(stem) + R.choice(["_v2", "_old", "_test", "_dev", "_local", "", str(R.randint(1, 25))])
        else:
            stem = tagged(stem)
            if label == "documents" and chance(.22):
                stem += R.choice([" final", " rev2", " - signed", "_draft"])
        name = stem + (suffix() if chance(.13) else "") + "." + (ext.upper() if chance(.05) else ext)
    extension = Path(name).suffix[1:].lower() or None
    size = None
    if chance(.79):
        lo, hi = SIZES[label]
        if extension in ("txt", "md", "ini", "log", "cfg", "csv", "xml", "json", "url"):
            lo, hi = 4, 16
        elif extension in ("wav", "mp4", "mkv", "mov", "zip", "7z"):
            lo = max(16, lo)
            hi = max(27, hi)
        size = int(2**R.uniform(lo, hi))
    return dict(kind="file", name=name, extension=extension, size_bytes=size,
                placement="file_away" if chance(.96) else "group", **meta)


def build():
    R.seed(SEED)
    pools = catalog()
    rows = []
    keys = "kind name target exe extension publisher description folder_context usage icon_colors size_bytes label secondary placement".split()
    seen = {json.dumps({k: item[k] for k in keys}, sort_keys=True)
            for pool in pools.values() for item in pool if "id" in item}
    for label in APPS + FILES:
        remaining = PER_LABEL
        while remaining:
            if label in APPS:
                data = application(label, pools)
            elif chance({"code_project": .63, "misc_file": .46}.get(label, .1)):
                data = folder(label, pools)
            else:
                data = loose(label, pools)
            row = dict.fromkeys(keys)
            row.update(label=label, secondary=[], folder_context=[])
            row.update(data)
            signature = json.dumps(row, sort_keys=True)
            if signature in seen:
                continue
            seen.add(signature)
            rows.append(row)
            remaining -= 1
    R.shuffle(rows)
    with (ROOT / "generated.jsonl").open("w", encoding="utf-8", newline="\n") as output:
        for i, row in enumerate(rows, 1):
            item = dict(id=f"g{i:05d}", **row, source="codex-generator")
            output.write(json.dumps(item, ensure_ascii=False, separators=(",", ":")) + "\n")
    print(f"Wrote {len(rows)} rows ({PER_LABEL} per label)")


if __name__ == "__main__":
    build()
