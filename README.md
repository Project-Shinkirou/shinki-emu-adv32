# Shinki ADV32

Native `shinki.emu.adv32` core for ShinkiEMU ABI v3. The `shinki-emu-adv32` runtime crate can also be embedded without the standalone adapter.

Standalone targets: Windows x64, Linux x64, macOS x64, and macOS ARM64. OpenHarmony ARM64 is an embedded Manager use case, not a standalone package target.

## Screenshots

Captured directly with `shinki-emu-headless run` (`shinki.emu.adv32` 0.1.0-beta.2, 1280×720) using user-supplied game data (*D.S. -Dal Segno-*).

<table>
  <tr>
    <td><img src="docs/assets/screenshots/title.webp" alt="Shinki ADV32 headless capture — D.S. -Dal Segno- title screen"></td>
    <td><img src="docs/assets/screenshots/gameplay.webp" alt="Shinki ADV32 headless capture — D.S. -Dal Segno- in-game dialogue scene"></td>
  </tr>
  <tr>
    <td align="center"><sub>Title screen &amp; layered sprite composition</sub></td>
    <td align="center"><sub>In-game dialogue UI &amp; CJK text rendering</sub></td>
  </tr>
</table>

## Build and test

Check out ShinkiEMU-CoreKit in `../CoreKit`. The fonts are included in this checkout; no Manager source is needed. Run the following from this directory on a supported native host, replacing `<target>` with the appropriate Rust target triple from [CI](.github/workflows/ci.yml):

```sh
cargo build --locked --workspace --target <target>
cargo test --locked --workspace --target <target>
```

Use the exact CoreKit commit recorded in [CI](.github/workflows/ci.yml). The release dependency check rejects FFmpeg Rust bindings.

### Android ARM64 standalone candidate

Install NDK `30.0.16248370` and cargo-ndk `4.1.2`, set `ANDROID_NDK_HOME` to that NDK, and run:

```sh
rustup target add aarch64-linux-android
cargo ndk -t arm64-v8a -P 28 build --locked --release --lib -p shinki-emu-core-shinki-emu-adv32
```

CoreKit stages the ARM64 ZIP from the release build’s Cargo output, as shown in [CI](.github/workflows/ci.yml). To test playback, use an ARM64 Android device and a Manager build that admits the matching ADV32 release and supplies `AndroidContextV1`. CPU compositing is the default. Verify native audio, movie playback, optional hardware compositing, and save persistence across suspend and resume on the device.

## CI packages

[The producer entry point](.shinki/core-ci.py) runs engine checks and records the locked release build. The pinned CoreKit `core-ci.yml` provides platform tools, resolves dependencies and license notices, and validates the staged package against the runtime descriptor. Routine pull requests check Linux x64. Branch pushes do not start a release.

Every hosted row builds its own release cdylib. CI resolves the native dependencies and licenses from that build's Cargo output, stages the ZIP, `core.json`, and `receipt.json` outside the checkout, and verifies the package before upload. The ABI descriptor and package use `0.0.0-ci.<run-number>` for pull requests, the exact `version` supplied to `workflow_dispatch`, or the SemVer in the release tag. The receipt and the manifest's `source-commit.txt` bind the archive to the ADV32 checkout SHA. The receipt records the archive SHA-256.

For historical FFmpeg-based packages see [corresponding source and rebuild instructions](docs/licenses/shinki-emu-adv32/FFMPEG.md). Check the actual closure for each release.

Outside release runs, private CI uploads the verified artifact. Public CI uploads it on manual dispatch with `upload_reviewed_artifact` enabled after license review.

### Publish a standalone release

1. Publish the required Manager release first. Review the exact dependency closure, corresponding sources and relinking requirements before tagging.
2. Tag a reviewed commit already on this repository's `main`. Use the exact product SemVer as the tag, for example `0.1.0-beta.1`, with no prefix. Reserve creation, updates, and deletion of these tags for release maintainers in the repository ruleset.
3. CoreKit verifies the desktop, Android and Web ZIPs and the iOS and OpenHarmony composition archives before publishing. The host signs the assembled mobile packages. For transient runner failures, rerun only the failed jobs.

## Local OpenHarmony integration

Use DevEco Studio's OpenHarmony 5.0.5 native SDK (API 17). Set `OHOS_SDK_NATIVE` to `sdk/default/openharmony/native` in that installation and configure Cargo's ARM64 OHOS linker and native compilers to use the SDK's Clang and sysroot. In that SDK-equipped shell, check the embedded runtime crate:

```sh
rustup target add aarch64-unknown-linux-ohos
cargo check --locked -p shinki-emu-adv32 --target aarch64-unknown-linux-ohos
```

This is an embedded build check. It does not produce a standalone archive or signed composition input.

See [origin revisions](ORIGINS.md) and [third-party notices](THIRD_PARTY_NOTICES.md). Commercial game data is supplied by the user.

## Licensing

This core as a whole is [GPL-3.0-only](LICENSE-GPL-3.0). Earlier grants remain valid for the code they cover. Retain the original [MIT](LICENSE-MIT) and [Apache](LICENSE-APACHE) notices. Third-party code and assets keep their own licenses.
