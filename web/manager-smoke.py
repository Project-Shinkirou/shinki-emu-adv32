"""Exercise a local Manager preview with its own catalog and Worker."""
import argparse
import base64
import json, math, struct, zlib, io, wave
from pathlib import Path
from urllib.parse import urlparse

from playwright.sync_api import sync_playwright


def fixture():
    def image(rgb):
        row = bytes([0, *rgb[::-1]]) + bytes(1279 * 3)
        return struct.pack("<4s8H", b"CRXG", 0, 0, 1280, 720, 2, 0, 0, 0) + zlib.compress(row * 720)

    tone = io.BytesIO()
    with wave.open(tone, "wb") as wav:
        wav.setparams((1, 2, 48000, 0, "NONE", ""))
        wav.writeframes(b"".join(struct.pack("<h", round(8000 * math.sin(i * math.tau * 440 / 48000)))
                                 for i in range(48000)))
    # Display A and play a voice. Each input wait guards the next background.
    script = struct.pack("<IIHHB", 1, 3, 0, 0xabb6, 0)
    script += b"\x49A\0\x4cvoice/tone\0" + (b"\x15\xff\0\x49B\0" + b"\x15\xff\0" * 8)
    return {
        "AdvData/MES/start.mes": script,
        "AdvData/GRP/A.crx": image((64, 128, 192)),
        "AdvData/GRP/B.crx": image((192, 128, 64)),
        "AdvData/VOICE/tone.pcm": tone.getvalue(),
    }


def save_fixture():
    files = fixture()
    for key in list(files):
        if key.endswith('.pcm'):
            del files[key]
    # The blank, never-loaded slot supplies the original save namespace only.
    # Slot zero must be created by the engine and restored by a later session.
    files["AdvData/SAVEDATA/TEST01.dat"] = bytes(0x56fe4)
    mes = struct.pack("<IIHHB", 1, 3, 0, 0xabb6, 0)
    wait = bytes([0x15, 0xff, 0])
    load = bytes([0x18, 0, 0])
    save = bytes([0x18, 4, 0])
    # Register surface 1 before committing the background. Native slots refer to it.
    a, b = bytes([0x49, 65, 0]), bytes([0x3c, 1, 66, 0, 0x49, 45, 0])
    # First pass: A -> missing slot -> A -> B + save -> A -> load B.
    # Reopen: A -> load B. Falling through without a slot would leave A.
    files["AdvData/MES/start.mes"] = mes + a + wait + load + a + wait + b + save + wait + a + wait + load + wait * 8
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("url", help="Loopback Manager preview with a local v3 feed")
    args = parser.parse_args()
    url = urlparse(args.url)
    if url.scheme != "http" or url.hostname not in ("localhost", "127.0.0.1", "::1"):
        parser.error("Use a loopback HTTP preview")
    probe = Path(__file__).with_name("manager-smoke.js").read_text("utf8")
    encoded = {p: base64.b64encode(b).decode("ascii") for p,b in fixture().items()}
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="chrome")
        page = browser.new_page()
        page.route("**/*", lambda route: (
            route.continue_() if urlparse(route.request.url).netloc == url.netloc else route.abort()
        ))

        def confirm_local(dialog):
            if (
                dialog.type == "confirm"
                and "shinki.emu.adv32" in dialog.message
                and url.netloc in dialog.message
            ):
                dialog.accept()
            else:
                dialog.dismiss()

        page.on("dialog", confirm_local)
        page.goto(args.url)
        page.wait_for_function("typeof window.shinki === 'function'")
        page.wait_for_selector("#splash", state="detached")
        events = page.evaluate(probe, encoded)
        print(json.dumps({"chrome": browser.version, "events": events}))
        browser.close()


if __name__ == "__main__":
    main()
