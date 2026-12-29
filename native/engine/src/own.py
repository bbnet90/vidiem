# Speech to words with the faster-whisper that is already on this computer.
#   python -I -c THIS LISTEN_PROGRAM VOICE_MODEL MODEL_FOLDER LANGUAGE|auto [cpu]  < sound (mono, 16000 Hz, float32)
# It prints the same lines as vidiem-listen. Where somebody speaks is found by vidiem-listen.
import ctypes, glob, json, os, subprocess, sys, sysconfig

program, voices, folder, language = sys.argv[1:5]
slow = "cpu" in sys.argv[5:]
raw = sys.stdin.buffer.read()


def fail(why):
    print("faster-whisper:", str(why).strip().splitlines()[-1] if str(why).strip() else type(why).__name__, file=sys.stderr)
    sys.exit(1)


found = subprocess.run([program, "--parts", voices], input=raw, capture_output=True)
if found.returncode:
    fail(found.stderr.decode(errors="replace"))
parts = json.loads(found.stdout)["parts"]
if not parts:
    print('{"end":true}')
    sys.exit(0)

try:
    import numpy as np

    if not slow:
        # The NVIDIA libraries that pip installs are not where the system looks
        base = os.path.join(sysconfig.get_paths()["purelib"], "nvidia")
        for pattern in ("cublas/lib/libcublasLt.so.*", "cublas/lib/libcublas.so.*", "cudnn/lib/libcudnn*.so.*"):
            for lib in sorted(glob.glob(os.path.join(base, pattern))):
                try:
                    ctypes.CDLL(lib, mode=ctypes.RTLD_GLOBAL)
                except OSError:
                    pass
    from faster_whisper import WhisperModel

    model = WhisperModel(folder, device="cpu" if slow else "cuda", compute_type="int8" if slow else "int8_float16", local_files_only=True)
except Exception as e:
    fail(e)

RATE = 16000
sound = np.nan_to_num(np.frombuffer(raw[: len(raw) // 4 * 4], dtype=np.float32), nan=0.0, posinf=0.0, neginf=0.0)
NEVER = ("Altyazı M.K", "Altyazı: M.K", "Amara.org", "Untertitelung des ZDF", "Sous-titrage Société Radio-Canada")
GOODBYE = ("zlediğiniz için teşekkür", "hanks for watching", "hank you for watching", "bone ol", "ubscribe")
MUSIC = ("Music", "music", "Müzik", "müzik", "Musik", "Musique", "Música", "Applause", "Alkış", "♪", "♪♪", "♪ ♪")


def hear(part, look):
    """The words of one part. `look`: how often this sound was heard already"""
    start, end = max(0.0, part[0][0] - 0.1), min(len(sound) / RATE, part[-1][1] + 0.1)
    piece = sound[int(start * RATE) : int(end * RATE)]
    segments, _ = model.transcribe(piece, language=language, beam_size=5, vad_filter=False, word_timestamps=True, condition_on_previous_text=False)
    segments = [s for s in segments if s.words]
    words = []
    for n, s in enumerate(segments):
        text = s.text.strip()
        plain = text.strip(" .")
        if not plain or plain in MUSIC or any(x in text for x in NEVER) or (text[0] in "[(" and text[-1] in "])"):
            continue
        said = [(start + w.start, start + w.end, w.probability, w.word) for w in s.words]
        after = start + segments[n + 1].words[0].start if n + 1 < len(segments) else end
        before = words[-1][0] if words else part[0][0]
        goodbye = any(x in text for x in GOODBYE)
        # Nobody says ten words in half a second
        if len(text) > 20 and len(text) > 40 * max(0.0, after - before):
            continue
        if len(said) > 3 and said[-1][0] - said[0][0] < 0.05 * len(said) and (look or goodbye):
            continue
        # Where no voice was found, only what the model is sure about
        doubt = sum(not any(sure and a - 0.3 <= w[0] <= b + 0.3 for a, b, sure in part) for w in said)
        if look or doubt * 2 > len(said):
            if goodbye or len({w[3] for w in said}) < 4 or sum(w[2] for w in said) / len(said) < 0.6:
                continue
        words += said
    if look >= 2:
        return words
    left = []
    for k in range(len(words) + 1):
        a = min(words[k - 1][1], words[k - 1][0] + 0.8) if k else part[0][0]
        b = words[k][0] if k < len(words) else part[-1][1]
        gap = [[max(a, x), min(b, y), sure] for x, y, sure in part if min(b, y) - max(a, x) > 0.2]
        if sum(y - x for x, y, _ in gap) > 1.5 and gap[-1][1] - gap[0][0] < (part[-1][1] - part[0][0]) * 0.9:
            left.append(gap)
    for gap in left:
        words += hear(gap, look + 1)
    return sorted(words)


def ends(words, part):
    """A word never goes on into the silence after it, or into the next word"""
    for n, (a, b, p, w) in enumerate(words):
        for x, y, _ in part:
            if x - 0.01 <= a < y:
                b = min(b, y)
        if n + 1 < len(words):
            b = min(b, words[n + 1][0])
        yield [round(a, 2), round(max(b, a + 0.04), 2), round(float(p), 3), w]


try:
    if language == "auto":
        a = max(parts, key=lambda p: p[-1][1] - p[0][0])
        language = model.detect_language(sound[int(a[0][0] * RATE) : int(a[-1][1] * RATE)])[0]
    for n, part in enumerate(parts):
        words = list(ends(hear(part, 0), part))
        print(json.dumps({"done": (n + 1) / len(parts), "language": language, "words": words}, ensure_ascii=False).encode("utf-8", "replace").decode("utf-8"), flush=True)
    print('{"end":true}', flush=True)
except BrokenPipeError:
    os._exit(1)
except Exception as e:
    fail(e)
os._exit(0)  # the graphics libraries sometimes stumble when they are closed
