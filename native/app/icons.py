"""Writes src/icons.rs: python3 app/icons.py path/to/lucide-static/font/info.json"""
import json, sys, pathlib
names = """house undo-2 redo-2 upload film music type captions blend palette sparkles shapes plus play pause skip-back skip-forward step-back step-forward camera maximize minimize
scissors slice scan-face trash-2 copy mic magnet zoom-in zoom-out scan volume-2 volume-x eye eye-off lock lock-open x check chevron-down chevron-left chevron-right keyboard settings folder-open file-plus search diamond flag
rotate-ccw arrow-left-to-line arrow-right-to-line snowflake link unlink audio-lines gauge crop wand-sparkles image download languages ellipsis flip-horizontal-2 flip-vertical-2 rewind layers square circle
triangle star heart arrow-right minus message-circle bold italic text-align-start text-align-center text-align-end save align-horizontal-distribute-center unfold-horizontal clipboard-paste info power""".split()
info = json.load(open(sys.argv[1]))
out = ["// Made by icons.py from Lucide"]
for n in names:
    code = info[n]["unicode"][2:-1]
    out.append(f'pub const {n.upper().replace("-", "_")}: &str = "\\u{{{int(code):x}}}";')
pathlib.Path(__file__).with_name("src").joinpath("icons.rs").write_text("\n".join(out) + "\n")
