"""ViDiem in Command Center: says what is installed, and opens or installs the app. Standard library only."""
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tarfile
import tempfile
import urllib.request

RELEASE = "https://api.github.com/repos/bbnet90/vidiem/releases/latest"
FILE = "ViDiem-linux-x86_64.tar.gz"
PROGRAM = Path.home() / ".local/lib/vidiem/vidiem"


def installed():
    """The version of the installed app, "?" when it does not say one, None without the app."""
    if not PROGRAM.is_file():
        return None
    try:
        said = subprocess.run([str(PROGRAM), "--version"], capture_output=True, text=True, timeout=3,
                              stdin=subprocess.DEVNULL).stdout
    except (OSError, ValueError, subprocess.TimeoutExpired):
        return "?"
    found = re.fullmatch(r"ViDiem ([\w.-]{1,20})\s*", said)
    return found[1] if found else "?"


def panel():
    version = installed()
    if version is None:
        return {"title": "ViDiem", "lines": ["Kurulu değil", "Enter: kur"]}
    return {"title": "ViDiem", "lines": ["Video düzenleyici", f"Kurulu sürüm: {version}", "Enter: aç"]}


def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": "vidiem-installer"})
    return urllib.request.urlopen(request, timeout=30)


def install():
    if sys.platform != "linux" or platform.machine() != "x86_64" or "com.termux" in os.environ.get("PREFIX", ""):
        print("ViDiem yalnızca 64 bit Intel/AMD işlemcili Linux masaüstünde çalışır.")
        return 1
    with fetch(RELEASE) as answer:
        release = json.load(answer)
    asset = next((a for a in release["assets"] if a["name"] == FILE), None)
    digest = (asset or {}).get("digest") or ""
    if not digest.startswith("sha256:"):
        print("Yayında doğrulanabilir bir Linux dosyası yok.")
        return 1
    print(f"ViDiem {release['tag_name']} GitHub'dan indirilip yalnızca senin hesabına kurulacak ({asset['size'] / 1e6:.0f} MB).")
    if input("Devam edilsin mi? [e/H] ").strip().lower() not in ("e", "evet", "y", "yes"):
        return 1
    with tempfile.TemporaryDirectory() as folder:
        target, check = Path(folder) / FILE, hashlib.sha256()
        with fetch(asset["browser_download_url"]) as source, open(target, "wb") as out:
            while part := source.read(1 << 20):
                check.update(part)
                out.write(part)
        if check.hexdigest() != digest.removeprefix("sha256:"):
            print("İndirilen dosya bozuk. Hiçbir şey kurulmadı.")
            return 1
        with tarfile.open(target) as packed:
            packed.extractall(folder, filter="data")
        return subprocess.run(["sh", str(Path(folder) / "vidiem/install.sh")]).returncode


def start():
    if not (os.environ.get("WAYLAND_DISPLAY") or os.environ.get("DISPLAY")):
        print("ViDiem bir pencere açar, burada ekran yok.")
        return 1
    subprocess.Popen([str(PROGRAM)], start_new_session=True,
                     stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    print("ViDiem açılıyor.")
    return 0


def main():
    if sys.argv[1:] == ["panel"]:
        print(json.dumps(panel(), ensure_ascii=False))
        return 0
    try:
        if installed() is None:
            code = install()
            if code or installed() is None:
                return code or 1
        return start()
    except (OSError, ValueError, KeyError, tarfile.TarError) as error:
        print(f"Olmadı: {error}")
        return 1
    except (EOFError, KeyboardInterrupt):
        return 1


if __name__ == "__main__":
    sys.exit(main())
