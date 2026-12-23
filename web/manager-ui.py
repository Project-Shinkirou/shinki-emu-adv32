"""Exercise a dedicated, single-core Manager v3 preview in Chrome. Run in an empty directory."""

import json, sys, subprocess, runpy
from pathlib import Path
from urllib.parse import urlparse
from playwright.sync_api import sync_playwright

here = Path(__file__).resolve().parent


def page(browser, url):
    p = browser.new_page(locale="en-US", viewport={"width": 1280, "height": 720})
    p.set_default_timeout(18000)
    p.route(
        "**/*",
        lambda route: (
            route.continue_()
            if route.request.url.startswith(
                ("http://" + urlparse(url).netloc + "/", "blob:", "data:")
            )
            else route.abort()
        ),
    )
    p.on("pageerror", lambda e: print("PAGE ERROR", str(e)[:300], flush=True))
    p.on(
        "console",
        lambda msg: (
            print(msg.type, msg.text[:200], flush=True) if msg.type == "error" else None
        ),
    )
    p.on(
        "dialog",
        lambda d: (
            d.accept()
            if d.type == "confirm"
            and (
                ("shinki.emu.adv32" in d.message and urlparse(url).netloc in d.message)
                or d.message.startswith("Choose a game or library folder")
            )
            else d.dismiss()
        ),
    )
    p.add_init_script("delete window.showDirectoryPicker")
    p.add_init_script(path=here / "manager-ui.js")
    p.goto(url)
    p.wait_for_function("typeof window.shinki==='function'")
    p.wait_for_selector("#splash", state="detached")
    return p


def install(p, folder):
    # English UI, 1280x720. Select Cores, ADV32, Install, Library, read-only import.
    p.mouse.click(40, 170)
    p.wait_for_timeout(1250)
    p.screenshot(path="cores.png")
    p.mouse.click(210, 300)
    p.wait_for_timeout(550)
    p.mouse.click(1182, 113)
    p.wait_for_timeout(1300)
    p.wait_for_function(
        """async()=>new Map(await (await import('./storage.js')).state('cores-v4-layout2-portable-v1')||[]).has('shinki.emu.adv32')""",
        timeout=30000,
    )
    p.mouse.click(38, 56)
    p.wait_for_timeout(550)
    with p.expect_file_chooser(timeout=6000) as c:
        p.locator("#readonly").click()
    c.value.set_files(str(Path(folder).resolve()))
    p.wait_for_timeout(2400)
    p.screenshot(path="library.png")


def launch(p):
    p.mouse.click(248, 288)
    p.wait_for_function("!document.querySelector('#stage').hidden")


def frame(p, color, timeout=6500):
    p.wait_for_function(
        """color=>adv.events.filter(e=>e[1]==='frame').at(-1)?.[3]===color && !document.querySelector('#stage').hidden""",
        arg=color,
        timeout=timeout,
    )


def leave(p):
    p.locator("#exit").evaluate("(el)=>el.click()")
    p.wait_for_function("document.querySelector('#stage').hidden")
    p.wait_for_timeout(420)


def dump(p, tag):
    data = p.evaluate(
        "()=>({events:adv.events,tracks:adv.tracks.map(t=>[t.ctx.state,t.peak])})"
    )
    print(json.dumps(data)[-850:], flush=True)
    Path(tag + ".json").write_text(json.dumps(data, indent=2))
    p.screenshot(path=tag + ".png")


def enter(p):
    p.keyboard.press("Enter")
    p.wait_for_timeout(360)


def save(p):
    launch(p)
    frame(p, "A")
    enter(p)
    frame(p, "A")
    enter(p)
    frame(p, "B")
    p.wait_for_function(
        "adv.events.some(e=>e[1]==='persist'&&e[3]==='AdvData/SAVEDATA/TEST00.dat'&&e[4]===0x56fe4)"
    )
    enter(p)
    frame(p, "A")
    enter(p)
    frame(p, "B")
    leave(p)
    launch(p)
    frame(p, "A")
    enter(p)
    frame(p, "B")
    leave(p)
    assert (
        len(
            p.evaluate(
                "adv.events.filter(e=>e[1]==='persist'&&e[3]==='AdvData/SAVEDATA/TEST00.dat'&&e[4]===0x56fe4)"
            )
        )
        == 1
    )


def movie(p):
    launch(p)
    frame(p, "A")
    p.keyboard.press("Enter")
    frame(p, "red")


def test(p):
    movie(p)
    for color in ["red", "green", "blue", "B"]:
        frame(p, color)
        p.screenshot(path=color + ".png")
    leave(p)
    movie(p)
    p.keyboard.press("F10")
    p.wait_for_function("adv.tracks.at(-1).ctx.state==='suspended'")
    start = p.evaluate("adv.tracks.at(-1).ctx.currentTime")
    p.wait_for_timeout(1200)
    assert p.evaluate("adv.tracks.at(-1).ctx.currentTime") - start < 0.1
    p.evaluate("async()=>await (await import('./player.js')).sessionAction('resume')")
    frame(p, "green")
    frame(p, "blue")
    frame(p, "B")
    leave(p)
    movie(p)
    p.keyboard.press("Escape")
    frame(p, "B", 1200)
    leave(p)
    movie(p)
    leave(p)
    launch(p)
    frame(p, "A")
    p.evaluate(
        """()=>{const old=adv.workers.at(-2);old.postMessage({type:'input',kind:4,code:13,x:0,y:0});old.postMessage({type:'close'})}"""
    )
    p.wait_for_timeout(600)
    frame(p, "A")
    p.keyboard.press("Enter")
    frame(p, "red")
    p.mouse.click(640, 360)
    frame(p, "B", 1400)
    leave(p)
    assert p.evaluate(
        'adv.tracks.length===5 && adv.tracks.every(t=>t.ctx.state==="closed")'
    )
    assert p.evaluate('adv.events.filter(e=>e[1]==="pulse").length===4')
    assert not p.evaluate('adv.events.some(e=>e[1]==="error")')


def broken(p):
    launch(p)
    frame(p, "A")
    p.keyboard.press("Enter")
    p.wait_for_function(
        "adv.events.some(e=>e[1]==='error' && e[3].includes('expected MPEG program stream'))"
    )
    p.wait_for_function(
        "document.querySelector('#stage').hidden && adv.tracks.at(-1).ctx.state==='closed'"
    )


def voice(p):
    launch(p)
    frame(p, "A")
    p.wait_for_function("adv.tracks.at(-1).peak>0.15")
    p.keyboard.press("Enter")
    frame(p, "B")
    leave(p)


if __name__ == "__main__":
    url = sys.argv[1]
    parsed = urlparse(url)
    if (
        parsed.hostname not in ("localhost", "127.0.0.1", "::1")
        or parsed.scheme != "http"
        or parsed.username
        or parsed.password
        or any(Path.cwd().iterdir())
    ):
        raise SystemExit("Use a fresh directory and loopback HTTP Manager preview")
    subprocess.run([sys.executable, str(here / "movie-fixture.py")], check=True)
    fixtures = runpy.run_path(str(here / "manager-smoke.py"))
    for folder, key in [("SaveLab", "save_fixture"), ("VoiceLab", "fixture")]:
        for path, data in fixtures[key]().items():
            target = Path(folder, path)
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
    with sync_playwright() as pw:
        b = pw.chromium.launch(channel="chrome")
        print(b.version)
        for folder, fn in [
            ("MovieLab", test),
            ("BrokenLab", broken),
            ("VoiceLab", voice),
            ("SaveLab", save),
        ]:
            p = page(b, url)
            try:
                install(p, folder)
                fn(p)
            finally:
                dump(p, folder)
                p.close()
        b.close()
