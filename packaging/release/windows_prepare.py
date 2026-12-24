"""Makes what windows.iss needs: an .ico for each app, and apps.gen.iss with one line per program and shortcut.
WHY: apps.tsv is the only list of apps, so Windows, macOS and Linux downloads cannot drift apart."""
from pathlib import Path
from PIL import Image

root = Path(__file__).resolve().parents[2]
rows = [l.split("|") for l in (root / "packaging/release/apps.tsv").read_text().splitlines() if l]
(root / "icons").mkdir(exist_ok=True)
files, icons, run = ["[Files]"], ["[Icons]"], []
for app, name, about, _ in rows:
    Image.open(root / f"apps/{app}/packaging/store300.png").save(
        root / f"icons/{app}.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
    files += [f'Source: "target\\release\\{app}.exe"; DestDir: "{{app}}"', f'Source: "icons\\{app}.ico"; DestDir: "{{app}}"']
    for where, extra in (("{group}", ""), ("{autodesktop}", "; Tasks: desktop")):
        icons.append(f'Name: "{where}\\{name}"; Filename: "{{app}}\\{app}.exe"; IconFilename: "{{app}}\\{app}.ico"; Comment: "{about}"{extra}')
(root / "packaging/release/apps.gen.iss").write_text("\n".join(files + icons) + "\n")
