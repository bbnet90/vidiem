#!/usr/bin/python3
"""ViDiem as a Linux window: the page inside GTK and WebKit, plus files, saved projects and captions. No server."""
import base64
import hashlib
import json
import mimetypes
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
gi.require_version("WebKit", "6.0")
gi.require_version("JavaScriptCore", "6.0")
from gi.repository import Adw, Gdk, Gio, GLib, Gtk, JavaScriptCore, WebKit  # noqa: E402

try:
    gi.require_version("Secret", "1")
    from gi.repository import Secret
except (ImportError, ValueError):
    Secret = None

APP_ID = "io.github.bbnet90.ViDiem"
HERE = Path(__file__).resolve().parent
PAGE = next((p for p in (HERE / "dist", HERE.parent / "dist") if (p / "index.html").is_file()), HERE)
DATA = Path(GLib.get_user_data_dir()) / "vidiem"
CONFIG = Path(GLib.get_user_config_dir()) / "vidiem"
SMALL = Path(GLib.get_user_cache_dir()) / "vidiem"  # working copies of heavy videos: can be made again at any time
OPENROUTER = "https://openrouter.ai/api/v1/audio/transcriptions"
KINDS = {
    "image": ["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg", "avif"],
    "audio": ["mp3", "wav", "ogg", "oga", "opus", "flac", "m4a", "aac"],
    "video": ["mp4", "mov", "mkv", "webm", "m4v", "ts", "avi"],
    "subtitles": ["srt", "vtt"],
    "project": ["vidiem"],
}
KINDS["media"] = KINDS["video"] + KINDS["image"] + KINDS["audio"]
RECORDER = ["pw-record", "--rate", "48000", "--channels", "1"]
PART = 16 << 20  # the most that is read at once
NAME = re.compile(r"[A-Za-z0-9_-]{1,40}")


def write_safely(path, text, mode=0o644):
    """Replaces a file in one step, so that a crash never leaves half a file."""
    path.parent.mkdir(parents=True, exist_ok=True)
    handle, name = tempfile.mkstemp(dir=path.parent, prefix=".new-")
    try:
        with os.fdopen(handle, "w", encoding="utf-8") as out:
            out.write(text)
            out.flush()
            os.fsync(out.fileno())
        os.chmod(name, mode)
        os.replace(name, path)
    except BaseException:
        Path(name).unlink(missing_ok=True)
        raise


def read_json(path, other):
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return other


class Key:
    """The OpenRouter key: in the system's password store, or in a file only this user can read. The page never gets it."""
    file = CONFIG / "openrouter-key"
    words = {"app": APP_ID, "kind": "openrouter"}
    schema = Secret and Secret.Schema.new(APP_ID, Secret.SchemaFlags.NONE, {"app": Secret.SchemaAttributeType.STRING, "kind": Secret.SchemaAttributeType.STRING})

    @classmethod
    def load(cls):
        if Secret:
            try:
                if found := Secret.password_lookup_sync(cls.schema, cls.words, None):
                    return found
            except GLib.Error:
                pass
        try:
            return cls.file.read_text(encoding="utf-8").strip() or None
        except OSError:
            return None

    @classmethod
    def save(cls, key):
        cls.file.unlink(missing_ok=True)
        if Secret:
            try:
                if not key:
                    Secret.password_clear_sync(cls.schema, cls.words, None)
                    return
                if Secret.password_store_sync(cls.schema, cls.words, Secret.COLLECTION_DEFAULT, "ViDiem: OpenRouter", key, None):
                    return
            except GLib.Error:
                pass
        if key:
            write_safely(cls.file, key, 0o600)


def transcribe(body):
    key = Key.load()
    if not key:
        return {"status": 401, "body": {"error": {"message": "no key"}}}
    request = urllib.request.Request(OPENROUTER, json.dumps(body).encode(), {"Authorization": "Bearer " + key, "Content-Type": "application/json", "X-Title": "ViDiem"})
    try:
        with urllib.request.urlopen(request, timeout=300) as answer:
            return {"status": answer.status, "body": json.loads(answer.read(20 << 20))}
    except urllib.error.HTTPError as error:
        try:
            return {"status": error.code, "body": json.loads(error.read(1 << 20))}
        except ValueError:
            return {"status": error.code, "body": None}
    except (OSError, ValueError) as error:
        return {"status": 0, "body": {"error": {"message": str(getattr(error, "reason", error))}}}


class SmallCopies:
    """Makes light copies of heavy videos for the preview, one after the other, with ffmpeg."""
    one, state = threading.Lock(), threading.Lock()
    running, closed = None, False

    @classmethod
    def make(cls, path):
        if not shutil.which("ffmpeg"):
            return None
        state = os.stat(path)
        place = SMALL / (hashlib.sha256(f"{path}|{state.st_size}|{state.st_mtime_ns}|1".encode()).hexdigest()[:32] + ".mp4")
        with cls.one:
            if place.is_file():
                os.utime(place)
                return str(place)
            place.parent.mkdir(parents=True, exist_ok=True)
            half = place.with_suffix(".part")
            size = "scale='if(gt(iw,ih),-2,720)':'if(gt(iw,ih),720,-2)':flags=fast_bilinear,format=yuv420p"
            for coder in (["libx264", "-preset", "ultrafast", "-crf", "24"], ["h264_nvenc", "-preset", "p2", "-cq", "26"], ["libopenh264", "-b:v", "6M"]):
                with cls.state:
                    if cls.closed:
                        return None
                    program = cls.running = subprocess.Popen(["nice", "-n", "10", "ffmpeg", "-v", "error", "-nostdin", "-y", "-i", "file:" + path, "-map", "0:v:0", "-an", "-sn", "-dn", "-map_metadata", "-1",
                                                          "-vf", size, "-c:v", *coder, "-g", "15", "-bf", "0", "-fps_mode", "passthrough", "-f", "mp4", "file:" + str(half)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                good = program.wait() == 0
                with cls.state:
                    cls.running = None
                if good:
                    os.replace(half, place)
                    return str(place)
                half.unlink(missing_ok=True)
        return None

    @classmethod
    def stop(cls):
        with cls.state:
            cls.closed = True
            if cls.running:
                cls.running.terminate()

    @staticmethod
    def tidy():
        """Copies that nobody used for 30 days go away."""
        for place in SMALL.glob("*.mp4"):
            try:
                if time.time() - place.stat().st_mtime > 30 * 86400:
                    place.unlink(missing_ok=True)
            except OSError:
                pass


class Host:
    """What the page may ask for. Media is only read from files the person chose, dropped or saved in a project."""

    def __init__(self, window):
        self.window = window
        self.allowed, self.targets, self.writing = set(), set(), {}
        self.recorder = None  # the program that listens, and its file

    def allow(self, path):
        path = Path(path)
        if path.suffix[1:].lower() not in KINDS["media"] + KINDS["subtitles"] or not path.is_file():
            return None
        self.allowed.add(str(path))
        return {"path": str(path), "name": path.name, "size": path.stat().st_size}

    def place(self, project):
        if not isinstance(project, str) or not NAME.fullmatch(project):
            raise ValueError("Wrong project name")
        return DATA / "projects" / (project + ".vidiem")

    def do_look(self, d):
        return [self.allow(p) for p in d["paths"]]

    def do_readText(self, d):
        if d["path"] not in self.allowed:
            raise PermissionError("This file was not chosen")
        if os.path.getsize(d["path"]) > 20 << 20:
            raise ValueError("The file is too large")
        data = Path(d["path"]).read_bytes()
        for code in ("utf-8-sig", "cp1254"):
            try:
                return data.decode(code)
            except UnicodeDecodeError:
                continue
        return data.decode("latin-1")

    def target(self, path):
        if path not in self.targets:
            raise PermissionError("This place was not chosen")
        return Path(path)

    def do_writeText(self, d):
        write_safely(self.target(d["path"]), d["text"])

    def do_writeOpen(self, d):
        path = self.target(d["path"])
        handle, name = tempfile.mkstemp(dir=path.parent, prefix="." + path.name.encode()[:80].decode(errors="ignore") + "-", suffix=".part")
        number = os.path.basename(name)
        self.writing[number] = (os.fdopen(handle, "wb"), name, path)
        return number

    def do_writeClose(self, d):
        out, name, path = self.writing.pop(d["id"])
        try:
            out.close()
            if d["keep"]:
                os.chmod(name, 0o644)
                os.replace(name, path)
        finally:
            Path(name).unlink(missing_ok=True)

    def stop_writing(self):
        for number in list(self.writing):
            try:
                self.do_writeClose({"id": number, "keep": False})
            except OSError:
                pass

    def do_show(self, d):
        Gtk.FileLauncher.new(Gio.File.new_for_path(str(self.target(d["path"])))).open_containing_folder(self.window, None, None)

    def do_projects(self, _d):
        cards = []
        for place in (DATA / "projects").glob("*.card"):
            card = read_json(place, None)
            if isinstance(card, dict) and card.get("id") == place.stem and isinstance(card.get("changed"), (int, float)) and place.with_suffix(".vidiem").is_file():
                cards.append(card)
        return sorted(cards, key=lambda c: -c["changed"])

    def do_projectLoad(self, d):
        project = json.loads(self.place(d["id"]).read_text(encoding="utf-8"))
        for source in project.get("sources", []):
            self.allow(source["path"])
        return project

    def do_projectSave(self, d):
        project = d["project"]
        place = self.place(project["id"])
        if place.is_file():
            old = place.with_suffix(".before")
            old.unlink(missing_ok=True)
            os.link(place, old)
        write_safely(place, json.dumps(project, ensure_ascii=False))
        card = {"id": project["id"], "name": project["name"], "changed": project["changed"], "duration": d["duration"], "picture": d["picture"]}
        write_safely(place.with_suffix(".card"), json.dumps(card, ensure_ascii=False))

    def do_projectDelete(self, d):
        """Into the wastebasket, not gone."""
        place = self.place(d["id"])
        Gio.File.new_for_path(str(place)).trash(None)
        for other in (".card", ".before"):
            place.with_suffix(other).unlink(missing_ok=True)

    def do_settings(self, _d):
        return read_json(CONFIG / "settings.json", {})

    def do_settingsSave(self, d):
        write_safely(CONFIG / "settings.json", json.dumps(d, ensure_ascii=False, indent=2))

    def do_keyState(self, _d):
        return Key.load() is not None

    def do_keySave(self, d):
        Key.save(d["key"])

    def do_fonts(self, _d):
        return sorted({f.get_name() for f in self.window.get_pango_context().list_families()}, key=str.casefold)

    def folder(self, project):
        folder = self.place(project).with_suffix(".files")
        folder.mkdir(parents=True, exist_ok=True)
        return folder

    def do_recordStart(self, d):
        """The microphone is only open between this and recordStop."""
        if self.recorder:
            raise ValueError("Already recording")
        if not shutil.which(RECORDER[0]):
            raise ValueError("pw-record is missing. Install pipewire-utils.")
        handle, name = tempfile.mkstemp(dir=self.folder(d["project"]), prefix="voice-", suffix=".wav")
        os.close(handle)
        self.recorder = (subprocess.Popen([*RECORDER, name], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL), name)

    def do_recordStop(self, d):
        if not self.recorder:
            return None
        (program, name), self.recorder = self.recorder, None
        program.send_signal(signal.SIGINT)
        try:
            program.wait(3)
        except subprocess.TimeoutExpired:
            program.kill()
            program.wait()
        if not d["keep"] or os.path.getsize(name) < 1000:
            os.unlink(name)
            return None
        return self.allow(name)

    def do_beside(self, d):
        """Files with these names in the folder of a file the person has just chosen."""
        if d["path"] not in self.allowed:
            raise PermissionError("This file was not chosen")
        return [self.allow(Path(d["path"]).parent / os.path.basename(name)) for name in d["names"]]

    def do_keepPicture(self, d):
        """A still of a video. It lives next to the saved project."""
        handle, name = tempfile.mkstemp(dir=self.folder(d["project"]), prefix="still-", suffix=".jpg")
        with os.fdopen(handle, "wb") as out:
            out.write(base64.b64decode(d["data"], validate=True))
        return self.allow(name)

    def do_started(self, _d):
        self.window.started()


class Window(Adw.ApplicationWindow):
    def __init__(self, app, files):
        super().__init__(application=app, title="ViDiem", default_width=1440, default_height=900)
        self.files, self.ready, self.closing = files, False, False
        self.host = Host(self)
        content = WebKit.UserContentManager()
        content.register_script_message_handler_with_reply("vidiem", None)
        content.connect("script-message-with-reply-received::vidiem", self.asked)
        context = WebKit.WebContext()
        context.register_uri_scheme("vidiem", self.served)
        safety = context.get_security_manager()
        safety.register_uri_scheme_as_secure("vidiem")
        safety.register_uri_scheme_as_cors_enabled("vidiem")
        self.view = WebKit.WebView(web_context=context, user_content_manager=content, network_session=WebKit.NetworkSession.new_ephemeral(), vexpand=True)
        settings = self.view.get_settings()
        settings.set_hardware_acceleration_policy(WebKit.HardwareAccelerationPolicy.ALWAYS)
        settings.set_media_playback_requires_user_gesture(False)
        settings.set_enable_developer_extras(bool(os.environ.get("VIDIEM_DEV")))
        settings.set_enable_write_console_messages_to_stdout(bool(os.environ.get("VIDIEM_DEV")))
        self.view.connect("decide-policy", self.stay_here)
        self.view.connect("context-menu", lambda *_: not os.environ.get("VIDIEM_DEV"))
        self.view.connect("web-process-terminated", self.crashed)
        drop = Gtk.DropTarget.new(Gdk.FileList, Gdk.DragAction.COPY)
        drop.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
        drop.connect("drop", self.dropped)
        self.view.add_controller(drop)
        box = Adw.ToolbarView(content=self.view)
        box.add_top_bar(Adw.HeaderBar())
        self.set_content(box)
        self.connect("close-request", self.close_asked)
        self.view.load_uri("vidiem://app/index.html")

    def stay_here(self, _view, decision, kind):
        if kind in (WebKit.PolicyDecisionType.NAVIGATION_ACTION, WebKit.PolicyDecisionType.NEW_WINDOW_ACTION):
            if not decision.get_navigation_action().get_request().get_uri().startswith("vidiem://app/"):
                decision.ignore()
                return True
        return False

    def event(self, name, data):
        self.view.evaluate_javascript(f"vidiemEvent({json.dumps(name)}, {json.dumps(data)})", -1, None, None, None, None)

    def started(self):
        self.ready = True
        if files := [f for f in map(self.host.allow, self.files) if f]:
            self.event("drop", files)

    def dropped(self, _target, value, _x, _y):
        self.event("drop", [f for f in (self.host.allow(g.get_path()) for g in value.get_files() if g.get_path()) if f])
        return True

    def close_asked(self, _window):
        """The page saves first. If it does not answer, the window closes anyway."""
        if self.closing or not self.ready:
            return False
        self.closing, timer = True, 0

        def leave():
            nonlocal timer
            timer = 0
            self.host.do_recordStop({"keep": True})
            self.close()
            return False

        def done(view, result):
            nonlocal timer
            if timer:
                GLib.source_remove(timer)
                timer = 0
            try:
                if view.call_async_javascript_function_finish(result).to_string() == "stay":
                    self.closing = False
                    return
            except GLib.Error:
                pass
            leave()
        self.view.call_async_javascript_function("return await vidiemClose()", -1, None, None, None, None, done)
        timer = GLib.timeout_add_seconds(6, leave)
        return True

    def crashed(self, *_):
        self.ready = False
        self.host.stop_writing()
        self.host.do_recordStop({"keep": True})
        self.view.load_uri("vidiem://app/index.html")

    # Questions from the page

    def asked(self, _content, value, reply):
        def answer(found=None, problem=None):
            text = json.dumps({"ok": problem is None, "value": found, "problem": problem})
            reply.return_value(JavaScriptCore.Value.new_string(value.get_context(), text))
            return False
        try:
            question = json.loads(value.to_string())
            name, data = question["name"], question["data"]
            if name == "pick":
                self.pick(data, answer)
            elif name == "saveAs":
                self.save_as(data, answer)
            elif name == "transcribe":
                body = data["body"]

                def work():
                    try:
                        found = transcribe(body)
                    except Exception as error:  # the page waits for an answer in any case
                        found = {"status": 0, "body": {"error": {"message": str(error)}}}
                    GLib.idle_add(answer, found)
                threading.Thread(target=work, daemon=True).start()
            elif name == "smallCopy":
                if data["path"] not in self.host.allowed:
                    raise PermissionError("This file was not chosen")

                def copy():
                    try:
                        made = SmallCopies.make(data["path"])
                    except OSError:
                        made = None
                    GLib.idle_add(lambda: answer(made and self.host.allow(made)))
                threading.Thread(target=copy, daemon=True).start()
            elif re.fullmatch(r"[a-zA-Z]+", name) and hasattr(self.host, "do_" + name):
                answer(getattr(self.host, "do_" + name)(data))
            else:
                answer(problem="Unknown question")
        except (OSError, ValueError, KeyError, TypeError, GLib.Error) as error:
            answer(problem=getattr(error, "strerror", None) or getattr(error, "message", None) or str(error))
        return True

    def pick(self, data, answer):
        dialog, filters, only = Gtk.FileDialog(), Gio.ListStore.new(Gtk.FileFilter), Gtk.FileFilter()
        for ending in KINDS[data["kind"]]:
            only.add_suffix(ending)
        filters.append(only)
        dialog.set_filters(filters)
        music = GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_MUSIC if data["kind"] == "audio" else GLib.UserDirectory.DIRECTORY_VIDEOS)
        last = getattr(self, "folder", None) or music
        if last:
            dialog.set_initial_folder(Gio.File.new_for_path(last))

        def done(dialog, result):
            try:
                chosen = list(dialog.open_multiple_finish(result))
            except GLib.Error:
                return answer([])
            files = [f for f in (self.host.allow(g.get_path()) for g in chosen if g.get_path()) if f]
            if files:
                self.folder = os.path.dirname(files[0]["path"])
            answer(files if data["multiple"] else files[:1])
        dialog.open_multiple(self, None, done)

    def save_as(self, data, answer):
        name = re.sub(r"[/\x00-\x1f]", "-", data["name"]).strip(". ")[:120] or "video"
        dialog = Gtk.FileDialog(initial_name=f"{name}.{data['kind']}")
        if folder := GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_VIDEOS):
            dialog.set_initial_folder(Gio.File.new_for_path(folder))

        def done(dialog, result):
            try:
                path = dialog.save_finish(result).get_path()
            except GLib.Error:
                return answer(None)
            if path and not path.lower().endswith("." + data["kind"]):
                path += "." + data["kind"]
                if os.path.exists(path):
                    return answer(problem="A file with this name is already there. Choose another name.")
            if path in self.host.allowed:
                return answer(problem="This file is used in the project. Choose another name.")
            self.host.targets.add(path)
            answer(path)
        dialog.save(self, None, done)

    # Files for the page

    def served(self, request):
        def send(data, kind="application/octet-stream", status=200):
            answer = WebKit.URISchemeResponse.new(Gio.MemoryInputStream.new_from_bytes(GLib.Bytes.new(data)), len(data))
            answer.set_content_type(kind)
            answer.set_status(status, None)
            request.finish_with_response(answer)
        address = urllib.parse.urlsplit(request.get_uri())
        values = dict(urllib.parse.parse_qsl(address.query))
        try:
            if address.path == "/media":
                path = values["path"]
                if path not in self.host.allowed:
                    return send(b"not chosen", "text/plain", 403)
                if "from" not in values:
                    if Path(path).suffix[1:].lower() not in KINDS["image"]:
                        return send(b"not a picture", "text/plain", 403)
                    return send(Path(path).read_bytes(), mimetypes.guess_type(path)[0] or "application/octet-stream")
                start, end = int(values["from"]), int(values["to"])
                with open(path, "rb") as file:
                    file.seek(start)
                    return send(file.read(max(0, min(end - start, PART))))
            if address.path == "/write" and request.get_http_method() == "POST":
                out = self.host.writing[values["id"]][0]
                out.seek(int(values["position"]))
                body = request.get_http_body()
                while body and (part := body.read_bytes(1 << 20, None).get_data()):
                    out.write(part)
                return send(b"ok", "text/plain")
            file = (PAGE / address.path.lstrip("/")).resolve()
            if file.is_relative_to(PAGE) and file.suffix in (".html", ".js", ".css", ".woff2") and file.is_file():
                kinds = {".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".woff2": "font/woff2"}
                return send(file.read_bytes(), kinds[file.suffix])
            send(b"not found", "text/plain", 404)
        except (OSError, ValueError, KeyError, GLib.Error) as error:
            send((getattr(error, "strerror", None) or str(error)).encode(), "text/plain", 500)


class App(Adw.Application):
    def __init__(self):
        super().__init__(application_id=APP_ID, flags=Gio.ApplicationFlags.HANDLES_OPEN)
        self.connect("activate", lambda _app: self.show([]))
        self.connect("open", lambda _app, files, _count, _hint: self.show([f.get_path() for f in files if f.get_path()]))

    def show(self, files):
        if window := self.get_active_window():
            window.files = files
            if window.ready:
                window.started()
        else:
            window = Window(self, files)
        window.present()


def main():
    GLib.set_application_name("ViDiem")
    Adw.StyleManager.get_default().set_color_scheme(Adw.ColorScheme.FORCE_DARK)
    SmallCopies.tidy()
    app = App()
    app.connect("shutdown", lambda _app: SmallCopies.stop())
    GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGINT, app.quit)
    return app.run(sys.argv)


if __name__ == "__main__":
    sys.exit(main())
