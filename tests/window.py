"""Runs a script inside the real ViDiem window with its own empty home. Usage: window.py script.js folder-with-media [picture.png]"""
import importlib.util
import json
import os
import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True
home = tempfile.mkdtemp(prefix="vidiem-test-")
for name in ("DATA", "CONFIG", "CACHE"):
    os.environ[f"XDG_{name}_HOME"] = home + "/" + name.lower()
os.environ["VIDIEM_DEV"] = "1"
spec = importlib.util.spec_from_file_location("vidiem", Path(__file__).parent.parent / "linux/vidiem.py")
vidiem = importlib.util.module_from_spec(spec)
spec.loader.exec_module(vidiem)
vidiem.Secret = None
from gi.repository import GLib, WebKit  # noqa: E402

script, media = Path(sys.argv[1]).read_text(), Path(sys.argv[2])
code = [1]


def save_as(window, data, answer):
    path = str(media / f"out-{data['name']}.{data['kind']}")
    window.host.targets.add(path)
    answer(path)


def pick(window, data, answer):
    if not data["multiple"]:  # finding a moved file
        return answer([window.host.allow(str(media / "moved" / "b.mp4"))])
    answer([f for f in (window.host.allow(str(p)) for p in sorted(media.glob("[a-z].*"))) if f])


served = vidiem.Window.served


def log_or_serve(window, request):
    path = request.get_uri().split("/app/", 1)[-1]
    if path.startswith("log-"):
        print(vidiem.urllib.parse.unquote(path[4:]), flush=True)
    served(window, request)


vidiem.Window.served = log_or_serve
vidiem.Host.do_log = lambda _self, text: print(text, flush=True)


def fake_openrouter(body):
    """Answers like the transcription service; nothing leaves the computer."""
    assert body["input_audio"]["format"] == "wav" and len(body["input_audio"]["data"]) > 1000
    words = "Merhaba dünya. Bu bir deneme altyazısı, ışık ve gölge.".split()
    return {"status": 200, "body": {"text": " ".join(words), "words": [{"word": w, "start": 1 + i * .4, "end": 1.35 + i * .4} for i, w in enumerate(words)]}}


vidiem.transcribe = fake_openrouter
# Stands in for the microphone: a steady tone
vidiem.RECORDER = ["ffmpeg", "-v", "error", "-y", "-re", "-f", "lavfi", "-i", "sine=frequency=500:sample_rate=48000", "-ac", "1"]
vidiem.Key.load = classmethod(lambda _c: "test")
vidiem.Window.save_as, vidiem.Window.pick = save_as, pick
normal = vidiem.Window.started


def started(window):
    normal(window)

    def done(view, result):
        try:
            text = view.call_async_javascript_function_finish(result).to_string()
            code[0] = 0 if "FAIL" not in text else 1
        except GLib.Error as error:
            print("ERROR", error.message, flush=True)

        def picture(view, result):
            view.get_snapshot_finish(result).save_to_png(sys.argv[3])
            app.quit()
        if len(sys.argv) > 3:
            view.get_snapshot(WebKit.SnapshotRegion.VISIBLE, WebKit.SnapshotOptions.NONE, None, picture)
        else:
            app.quit()
    window.view.call_async_javascript_function(script, -1, None, None, None, None, done)


vidiem.Window.started = started
vidiem.Window.crashed = lambda _w, _v, why: (print("ERROR: the page crashed", why, flush=True), app.quit())
app = vidiem.App()
app.set_flags(vidiem.Gio.ApplicationFlags.NON_UNIQUE)
GLib.timeout_add_seconds(int(os.environ.get("LIMIT", "45")), lambda: (print("ERROR: too slow", flush=True), app.quit()))
app.run([])
sys.exit(code[0])
