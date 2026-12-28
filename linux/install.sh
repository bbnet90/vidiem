#!/bin/sh
# Installs for the current user only. Asks before installing a missing system package. Run again to update.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
id=io.github.bbnet90.ViDiem
test -f "$here/dist/index.html" || { echo "Run 'npm install' and 'npm run build' first." >&2; exit 1; }
parts='import gi; gi.require_version("Gtk", "4.0"); gi.require_version("Adw", "1"); gi.require_version("WebKit", "6.0"); from gi.repository import Adw, WebKit'
if ! /usr/bin/python3 -c "$parts" 2>/dev/null; then
    # The names of the packages with the window and its web view (WebKitGTK 6.0)
    if command -v dnf >/dev/null; then get="sudo dnf install python3-gobject webkitgtk6.0 libadwaita"
    elif command -v apt >/dev/null; then get="sudo apt install python3-gi gir1.2-webkit-6.0 gir1.2-adw-1"
    elif command -v pacman >/dev/null; then get="sudo pacman -S --needed python-gobject webkitgtk-6.0 libadwaita"
    elif command -v zypper >/dev/null; then get="sudo zypper install python3-gobject typelib-1_0-WebKit-6_0 typelib-1_0-Adw-1"
    else get=""
    fi
    echo "ViDiem needs WebKitGTK 6.0, libadwaita and PyGObject. At least one of them is missing."
    if [ -z "$get" ]; then echo "Install them with the package manager of your system, then run this again." >&2; exit 1; fi
    echo "This command installs them:"; echo "    $get"
    if [ ! -t 0 ]; then echo "Run it, then run this script again." >&2; exit 1; fi
    printf "Run it now? It asks for your password. [y/N] "
    read -r answer
    case $answer in [yYeE]*) $get ;; *) echo "Nothing was installed." >&2; exit 1 ;; esac
    /usr/bin/python3 -c "$parts" 2>/dev/null || { echo "It still cannot be opened. This system may be too old for WebKitGTK 6.0." >&2; exit 1; }
fi
# The finished page replaces the old one as a whole; saved projects live in another folder
app=$data/vidiem/app
mkdir -p "$app/dist"
install -m644 "$here"/dist/index.html "$here"/dist/app.js "$here"/dist/app.css "$here"/dist/*.woff2 "$app/dist/"
install -m755 "$here/linux/vidiem.py" "$app/vidiem.py"
install -Dm644 "$here/linux/icon.svg" "$data/icons/hicolor/scalable/apps/$id.svg"
mkdir -p "$data/applications"
cat > "$data/applications/$id.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=ViDiem
Comment=Cut videos, add captions, music and effects
Comment[tr]=Video kes; altyazı, müzik ve efekt ekle
Exec=/usr/bin/python3 "$app/vidiem.py" %F
Icon=$id
Categories=AudioVideo;Video;AudioVideoEditing;
Keywords=video;edit;cut;captions;montaj;kurgu;altyazı;
MimeType=video/mp4;video/quicktime;video/x-matroska;video/webm;
StartupNotify=true
EOF
update-desktop-database "$data/applications" 2>/dev/null || true
# The command for the terminal. Another program with this name is left alone.
command=$HOME/.local/bin/vidiem
if [ -e "$command" ] && ! grep -q vidiem/app "$command"; then
    echo "$command belongs to another program and was not changed." >&2
else
    mkdir -p "$HOME/.local/bin"
    printf '#!/bin/sh\nexec /usr/bin/python3 "%s" "$@"\n' "$app/vidiem.py" > "$command"
    chmod 755 "$command"
fi
echo "Installed. Look for ViDiem in the app menu, or type: vidiem"
