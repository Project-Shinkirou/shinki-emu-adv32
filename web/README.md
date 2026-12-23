# ADV32 on a cooperative Worker

Use the sibling CoreKit checkout at
`96aa17b2126d573e15929d0a2b1add17d566d0c5` with the layout 2 browser bridge.
The producer pins RoukakuEngine at `7acb79146ca0bfb382a76563007caee5481ec491`.
Cargo replacement keys redirect the older transitive Git package IDs from
CoreKit. Check actual reachable dependencies and build with Rust stable,
the wasm32-unknown-emscripten target and Emscripten 6.0.6.

    python web/check-resolve.py 7acb79146ca0bfb382a76563007caee5481ec491
    python web/build.py

Package web/web.json and web/out with Manager Platforms/Web/web.py.
Use a local v3 catalog with the reviewed browser-portable-v1 variant and a Manager with portable PCM receipts, such as
`7af2ec8b041349b5e312a787e1b9104527b15956`. Manager 0.6.3 lacks the
required audioClock v1. A normal open requires 48 kHz and consumption
feedback. An incompatible host fails during open. No layout 1 fallback.

    python web/manager-smoke.py http://127.0.0.1:18794/shinkiemu/manager/stable/

## Runtime

Both targets use the same Game discovery, MES interpreter, VM tick,
CRX decoder, mixer and native save serializer. The native task keeps
its thread, platform video selection, device audio and hardware renderer.
The browser pumps bounded input batches on one Worker and uses CPU frame
leases. CoreKit supplies the session, FileTreeV1 and AudioOutputV1 bridge.
The producer owns ADV32 paths, mixer timing and script continuation.

The Worker mirrors the selected directory names in private MEMFS.
Immutable asset payloads stay with the host. Reads use at most 1 MiB
per service call. The single-session view limits nesting to 64 components
and the tree to 100000 entries. Only AdvData/SAVEDATA/ is writable.
Native serialization commits completed files to the Manager queue, with
a 64 MiB per-file limit and a 128 MiB save preload budget. FileTree flush
confirms queue handoff. Wait for Manager close to finish persistence.

The mixer caps outstanding PCM at 8192 frames including transferred samples.
Only played receipts advance movie audio. A paused session stops pumping.
Three seconds without consumption while audio is pending fails the session.
MPEG-PS with MPEG-1 video and optional MP2 uses the SDK's synchronous
MpegProgramStreamDecoder. Its seekable path requirement currently means
staging the requested cutscene only, limited to 64 MiB. Each pull allows
four packets, 16 MiB per picture, 64 KiB per audio packet and 64 MiB total.
This path requires neither WebCodecs nor cross-origin isolation.

## Synthetic fixtures

The smoke test generates its own MES, two CRX backgrounds and a WAV.
The save fixture seeds an empty namespace marker and exercises actual MES
slot writes and loads across sessions. From an empty output directory run
`python /path/to/adv32/web/movie-fixture.py` with FFmpeg and ffprobe installed.
MovieLab plays red, green and blue with two 1 kHz pulses and returns to the
second background. BrokenLab deliberately supplies the wrong container.
These fixtures do not establish compatibility with original game content.

To run the full Chrome UI regression, serve a dedicated loopback v3
preview listing only this core. Install Python Playwright and Chrome.
From an empty directory run the following command. The script uses
the English 1280x720 layout, imports read-only folders, records canvas
samples and Web Audio observations, and saves screenshots and JSON.
The analyser measures graph output, not physical speaker latency.

    python /path/to/adv32/web/manager-ui.py http://127.0.0.1:18794/shinkiemu/manager/stable/
