from pathlib import Path
import struct, wave, math, subprocess, json, hashlib, runpy

if any(Path(n).exists() for n in ("MovieLab", "BrokenLab", "pulses.wav", "clip.json")):
    raise SystemExit("Choose a fresh output directory")
base = runpy.run_path(str(Path(__file__).with_name("manager-smoke.py")))["fixture"]()
for folder in ("MovieLab", "BrokenLab"):
    for path, data in base.items():
        dest = Path(folder, path)
        dest.parent.mkdir(parents=True, exist_ok=True)
        if path.endswith(".crx"):
            dest.write_bytes(data)
    script = (
        struct.pack("<IIHHB", 1, 3, 0, 0xABB6, 0)
        + b"\x49A\0\x15\xff\0\x52intro\0\x49B\0"
        + b"\x15\xff\0" * 8
    )
    Path(folder, "AdvData/MES/start.mes").write_bytes(script)
    Path(folder, "AdvData/MOVIE").mkdir(exist_ok=True)
Path("BrokenLab/AdvData/MOVIE/intro.mpg").write_bytes(
    b"Unsupported synthetic media fixture"
)
with wave.open("pulses.wav", "wb") as w:
    w.setparams((1, 2, 48000, 0, "NONE", ""))
    w.writeframes(
        b"".join(
            struct.pack(
                "<h",
                (
                    round(9000 * math.sin(2 * math.pi * i / 48))
                    if i // 48000 in (1, 2) and i % 48000 < 5760
                    else 0
                ),
            )
            for i in range(144000)
        )
    )
clip = "MovieLab/AdvData/MOVIE/intro.mpg"
cmd = [
    "ffmpeg",
    "-nostdin",
    "-y",
    "-loglevel",
    "error",
    "-f",
    "rawvideo",
    "-pix_fmt",
    "rgb24",
    "-s",
    "320x180",
    "-r",
    "25",
    "-i",
    "pipe:0",
    "-i",
    "pulses.wav",
    "-c:v",
    "mpeg1video",
    "-bf",
    "0",
    "-g",
    "12",
    "-b:v",
    "512k",
    "-pix_fmt",
    "yuv420p",
    "-c:a",
    "mp2",
    "-ar",
    "48000",
    "-b:a",
    "192k",
    "-f",
    "mpeg",
    clip,
]
subprocess.run(
    cmd,
    input=b"".join(
        bytes(c) * 320 * 180 * 25 for c in [(230, 24, 24), (24, 230, 24), (24, 24, 230)]
    ),
    check=True,
)
probe = json.loads(
    subprocess.check_output(
        [
            "ffprobe",
            "-loglevel",
            "error",
            "-count_frames",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
            clip,
        ]
    )
)
assert probe["format"]["format_name"] == "mpeg" and [
    s["codec_name"] for s in probe["streams"]
] == ["mpeg1video", "mp2"]
probe["sha256"] = hashlib.sha256(Path(clip).read_bytes()).hexdigest()
probe["command"] = cmd
Path("clip.json").write_text(json.dumps(probe, indent=2))
print(
    [(s["codec_name"], s["nb_read_frames"], s["start_time"]) for s in probe["streams"]],
    probe["sha256"],
)
