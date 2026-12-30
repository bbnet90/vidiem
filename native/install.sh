#!/bin/sh
# Installs ViDiem for the current user only. Run it again to update.
set -eu
if [ "$(id -u)" = 0 ] && [ -z "${VIDIEM_ROOT:-}" ]; then echo "Run this without sudo: ViDiem is installed for your own user and needs no password." >&2; exit 1; fi
here=$(cd "$(dirname "$0")" && pwd)
if [ -d "$here/lib" ] && [ "$(uname -m)" != x86_64 ]; then echo "This download is for 64-bit Intel and AMD processors, not for $(uname -m)." >&2; exit 1; fi
data=${XDG_DATA_HOME:-}
case $data in /*) ;; *) data=$HOME/.local/share ;; esac
home=$HOME/.local/lib/vidiem
id=io.github.bbnet90.ViDiem
program=$here/vidiem
if [ ! -f "$program" ]; then
    program=$here/target/release/vidiem
    if command -v cargo >/dev/null; then (cd "$here" && cargo build --release -q -p vidiem)
    elif [ ! -f "$program" ]; then echo "There is no built program here. Install Rust (rustup.rs), then run this again." >&2; exit 1; fi
fi
if ldd "$program" | grep -q "not found"; then
    if ldd "$program" 2>&1 | grep -q "version .* not found"; then echo "This system is too old for this program. It needs one as new as Ubuntu 22.04 or Debian 12." >&2; exit 1; fi
    echo "These libraries are missing:" >&2; ldd "$program" | grep "not found" >&2
    if [ -d "$here/lib" ]; then echo "Install them with the package manager of your system. ALSA is called libasound2, alsa-lib or libasound2t64." >&2
    else echo "ViDiem needs the libraries of FFmpeg 9 and ALSA from your system." >&2; fi
    exit 1
fi
mkdir -p "$home/ai" "$HOME/.local/bin" "$data/applications"
# The download brings its own FFmpeg. New files take the place of old ones, so a running ViDiem is not disturbed.
if [ -d "$here/lib" ]; then
    mkdir -p "$home/lib"
    for f in "$here"/lib/*; do n=$home/lib/$(basename "$f"); cp -f "$f" "$n.new"; mv -f "$n.new" "$n"; done
fi
# A running ViDiem keeps its old file; the new one takes its place at the next start
if command -v strip >/dev/null; then strip -o "$home/vidiem.new" "$program"; else cp "$program" "$home/vidiem.new"; fi
chmod 755 "$home/vidiem.new"
mv -f "$home/vidiem.new" "$home/vidiem"
# The files for finding people. Without them only "cut out people" and the following of people are missing.
ai=${VIDIEM_AI:-$here/ai}
if [ -d "$ai" ]; then for f in "$ai"/*; do [ -f "$f" ] || continue; cp -f "$f" "$home/ai/$(basename "$f").new"; mv -f "$home/ai/$(basename "$f").new" "$home/ai/$(basename "$f")"; done
fi
[ -f "$home/ai/modnet.onnx" ] || echo "Note: modnet.onnx is missing in the folder 'ai', so people cannot be cut out. See README.md."
[ -f "$home/ai/vidiem-listen" ] || echo "Note: vidiem-listen is missing in the folder 'ai', so captions need the internet. See README.md."
install -Dm644 "$here/app/assets/icon.svg" "$data/icons/hicolor/scalable/apps/$id.svg"
# Signs with a meaning in menu entries
exec=$(printf '%s' "$home/vidiem" | sed -e 's/[\\"`$]/\\&/g' -e 's/\\/\\\\/g' -e 's/%/%%/g')
cat > "$data/applications/$id.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=ViDiem
Comment=Cut videos, add captions, music and effects
Comment[tr]=Video kes; altyazı, müzik ve efekt ekle
Exec="$exec" %F
Icon=$id
Categories=AudioVideo;Video;AudioVideoEditing;
Keywords=video;edit;cut;captions;montaj;kurgu;altyazı;
MimeType=video/mp4;video/quicktime;video/x-matroska;video/webm;
StartupNotify=true
StartupWMClass=$id
EOF
update-desktop-database "$data/applications" 2>/dev/null || true
command=$HOME/.local/bin/vidiem
if [ -L "$command" ]; then case $(readlink "$command") in */vidiem/vidiem) other= ;; *) other=1 ;; esac
elif [ -e "$command" ] && ! grep -q "vidiem/" "$command"; then other=1; else other=; fi
if [ -n "$other" ]; then echo "$command belongs to another program and was not changed." >&2
else ln -sf "$home/vidiem" "$command"; fi
if [ -d "$here/licenses" ]; then mkdir -p "$home/licenses"; cp -f "$here"/licenses/* "$home/licenses/"; fi
echo "Installed. Look for ViDiem in the app menu, or type: vidiem"
