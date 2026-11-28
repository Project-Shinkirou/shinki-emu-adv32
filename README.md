# Shinki ADV32

Native `shinki.emu.adv32` core for ShinkiEMU ABI v3. The `shinki-emu-adv32` runtime crate can also be embedded without the standalone adapter.

Standalone targets: Windows x64, Linux x64, macOS x64, and macOS ARM64. OpenHarmony ARM64 is an embedded Manager use case, not a standalone package target.

## Build

Check out ShinkiEMU-CoreKit in `../CoreKit`. The fonts are included in this checkout; no Manager source is needed. Run the following from this directory on a supported native host, replacing `<target>` with the appropriate Rust target triple from [CI](.github/workflows/ci.yml):

```sh
cargo build --locked --workspace --target <target>
```

The ADV32 adapter builds FFmpeg using CoreKit's pinned vcpkg configuration. Use the exact CoreKit commit recorded in [CI](.github/workflows/ci.yml). The workflow lists the host prerequisites and makes the built FFmpeg libraries available to tests on Windows and Linux. If CoreKit is private, set `COREKIT_READ_TOKEN` to a read-only token for it.

See [origin revisions](ORIGINS.md) and [third-party notices](THIRD_PARTY_NOTICES.md). Commercial game data is supplied by the user.
