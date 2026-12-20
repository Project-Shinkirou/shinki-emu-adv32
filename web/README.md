# ADV32 browser core

Build with Rust stable (tested with 1.100.1), wasm32-unknown-emscripten,
Emscripten 6.0.6, and the CoreKit v4 browser SDK in ../CoreKit. The local
integration uses CoreKit 332a2e9ebc301efdc3a667819fbf932cdf5b5083 and
RoukakuEngine 923b3e243e94b7df53140fd095452ce1c83521b3 through an external
Cargo patch and matching temporary lockfile. Apply that dependency overlay
before running the locked build. The repository's original remote engine
revision has not been validated for Web.

Run `python web/build.py` with the Emscripten SDK active. Package web/web.json
and web/out with Manager's Platforms/Web/web.py package_core and write_feed.
Serve the preview with that feed on loopback. Run
`python web/manager-smoke.py http://127.0.0.1:18794/` with Playwright and
Chrome installed. The smoke test accepts local installation of this core
in a fresh browser context. It generates its own MES, CRX and WAV data.

The Worker pumps one VM tick at a time, reads immutable files by range,
and presents CPU RGBA8 at the logical resolution. Select the folder
containing AdvData/MES/start.mes. Only AdvData/SAVEDATA files use the
session overlay. A marker checks overlay isolation, not game save semantics.
The audio callback requests 48 kHz stereo mixer frames and converts to the
host rate with nearest-neighbor sampling. Movie decoding requires a worker
thread and is excluded on Web. Native builds retain their device, GPU and
movie features.

These checks cover synthetic playback. They do not establish compatibility
with commercial content, movie support, device audio quality or frame rates.
