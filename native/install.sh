#!/bin/sh
# Installs ViDiem for the current user only. Run it again to update.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
home=$HOME/.local/lib/vidiem
id=io.github.bbnet90.ViDiem
program=$here/vidiem
if [ ! -f "$program" ]; then
    program=$here/target/release/vidiem
    if command -v cargo >/dev/null; then (cd "$here" && cargo build --release -q -p vidiem)
    elif [ ! -f "$program" ]; then echo "There is no built program here. Install Rust (rustup.rs), then run this again." >&2; exit 1; fi
fi
if ldd "$program" | grep -q "not found"; then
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
if [ -f "$ai/modnet.onnx" ]; then for f in "$ai"/*; do cp -f "$f" "$home/ai/$(basename "$f").new"; mv -f "$home/ai/$(basename "$f").new" "$home/ai/$(basename "$f")"; done
elif [ ! -f "$home/ai/modnet.onnx" ]; then echo "Note: the folder 'ai' is missing, so people cannot be cut out. See README.md."; fi
install -Dm644 "$here/app/assets/icon.svg" "$data/icons/hicolor/scalable/apps/$id.svg"
cat > "$data/applications/$id.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=ViDiem
Comment=Cut videos, add captions, music and effects
Comment[tr]=Video kes; altyazı, müzik ve efekt ekle
Exec="$home/vidiem" %F
Icon=$id
Categories=AudioVideo;Video;AudioVideoEditing;
Keywords=video;edit;cut;captions;montaj;kurgu;altyazı;
MimeType=video/mp4;video/quicktime;video/x-matroska;video/webm;
StartupNotify=true
StartupWMClass=$id
EOF
update-desktop-database "$data/applications" 2>/dev/null || true
command=$HOME/.local/bin/vidiem
if [ -e "$command" ] && [ ! -L "$command" ] && ! grep -q "vidiem/" "$command"; then echo "$command belongs to another program and was not changed." >&2
else ln -sf "$home/vidiem" "$command"; fi
if [ -d "$here/licenses" ]; then mkdir -p "$home/licenses"; cp -f "$here"/licenses/* "$home/licenses/"; fi
echo "Installed. Look for ViDiem in the app menu, or type: vidiem"
