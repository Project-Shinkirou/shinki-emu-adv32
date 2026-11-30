# Shinki ADV32

Native `shinki.emu.adv32` core for ShinkiEMU ABI v3. The `shinki-emu-adv32` runtime crate can also be embedded without the standalone adapter.

Standalone targets: Windows x64, Linux x64, macOS x64, and macOS ARM64. OpenHarmony ARM64 is an embedded Manager use case, not a standalone package target.

## Build and test

Check out ShinkiEMU-CoreKit in `../CoreKit`. The fonts are included in this checkout; no Manager source is needed. Run the following from this directory on a supported native host, replacing `<target>` with the appropriate Rust target triple from [CI](.github/workflows/ci.yml):

```sh
cargo build --locked --workspace --target <target>
cargo test --locked --workspace --target <target>
```

The ADV32 adapter builds FFmpeg using CoreKit's pinned vcpkg configuration. Use the exact CoreKit commit recorded in [CI](.github/workflows/ci.yml). The workflow lists the host prerequisites and makes the built FFmpeg libraries available to tests on Windows and Linux. If CoreKit is private, set `COREKIT_READ_TOKEN` to a read-only token for it.

## CI packages

Every hosted row builds its own release cdylib. CI resolves the native dependencies and licenses from that build's Cargo output, stages the ZIP, `core.json`, and `receipt.json` outside the checkout, and verifies the package before upload. The ABI descriptor and package use `0.1.0-ci.<run-number>` for branch pushes and pull requests, the exact `version` supplied to `workflow_dispatch`, or the SemVer in the release tag. The receipt and the manifest's `source-commit.txt` bind the archive to the ADV32 checkout SHA. The job summary records the verified archive SHA-256.

Outside release runs, private CI uploads the verified artifact. Public CI uploads it on manual dispatch with `upload_reviewed_artifact` enabled after license review.

### Publish a standalone release

1. Review redistribution and publish the required ShinkiEMU Manager release first. Have the matching source manifest available from [ShinkiEMU-Sources](https://github.com/Project-Shinkirou/ShinkiEMU-Sources/releases) at `releases/download/<tag>/manifest.json`.
2. On a reviewed commit already on this repository's `main`, create and push a new `core-shinki-emu-adv32-v<SemVer>` tag, for example `core-shinki-emu-adv32-v1.2.3`. Reserve creation, updates, and deletion of these tags for release maintainers in the repository ruleset.
3. CI publishes only the verified standalone ZIPs after all four target jobs succeed. OpenHarmony is separate. If the build needs a retry, rerun all jobs for that tag run.

## Local OpenHarmony integration

Use DevEco Studio's OpenHarmony 5.0.5 native SDK (API 17). Set `OHOS_SDK_NATIVE` to `sdk/default/openharmony/native` in that installation and configure Cargo's ARM64 OHOS linker and native compilers to use the SDK's Clang and sysroot. In that SDK-equipped shell, check the embedded runtime crate:

```sh
rustup target add aarch64-unknown-linux-ohos
cargo check --locked -p shinki-emu-adv32 --target aarch64-unknown-linux-ohos
```

This is an embedded build check. It does not produce a standalone archive or signed composition input.

See [origin revisions](ORIGINS.md) and [third-party notices](THIRD_PARTY_NOTICES.md). Commercial game data is supplied by the user.
