# FFmpeg source and relinking for Shinki ADV32

Shinki ADV32 uses FFmpeg 7.1.2 under the GNU Lesser General Public License, version 2.1 or later. See `licenses/ffmpeg/copyright` in the core ZIP and `COPYING.LGPLv2.1` in the FFmpeg source archive. Recipients may modify the combination for their own use and reverse engineer it to debug those modifications.

## Source for this package

Find these files next to this notice in `licenses/ffmpeg-source/`:

- `ffmpeg-ffmpeg-n7.1.2.tar.gz`: unmodified source archive checked against the vcpkg port's SHA-512.
- `vcpkg-ffmpeg-port.tar.gz`: the exact vcpkg FFmpeg port, including its complete patch set and build scripts. The portfile lists the patches actually applied and their order. `VCPKG-LICENSE.txt` covers the vcpkg files.
- `core-source.tar.gz` and `ffmpeg-provider-source.tar.gz`: the ADV32 and CoreKit build inputs, including the Cargo lockfiles, the entry crate, resources, build scripts, vcpkg manifest and triplets. README screenshots are omitted. `licenses/pinned-sources.txt` records the other locked Git sources. Cargo fetches those exact revisions and the registry sources with checksums from `Cargo.lock`.
- `build.json`: the target, selected source revisions, actual FFmpeg configure string and license, native input digests, toolchain information and the digest of the Cargo-built core before staging. The outer `core.json` hashes the packaged files, including this source and the final core; on macOS, staging changes the install name and ad-hoc signs the core before hashing.

The vcpkg source and bootstrap scripts are available at the `vcpkg_commit` in `build.json` in [microsoft/vcpkg](https://github.com/microsoft/vcpkg). The Rust, OS and Android SDK toolchains are installed separately; no game data, Manager source or production signing keys are needed to relink this core.

## Rebuild with modified FFmpeg

1. Extract both source tarballs into a new directory without spaces in its path. Keep `Core` and `CoreKit` as siblings. Use the tooling and host for the `target` in `build.json`, following `.github/workflows/ci.yml` in the extracted `Core`. For Android use a Linux x64 build host, NDK `30.0.16248370` and cargo-ndk `4.1.2`. The macOS targets use native Xcode and target macOS 13.0.
2. Extract `vcpkg-ffmpeg-port.tar.gz` into a separate `overlay` directory, yielding `overlay/ffmpeg/portfile.cmake`. Make a patch against FFmpeg 7.1.2 with the shipped patches applied, and add it at the end of the `PATCHES` list in that portfile. A test modification can change the `AVERROR_INVALIDDATA` description in `libavutil/error.c` to a distinctive string without changing the ABI.
3. Use a new Cargo target directory and the new checkout's `.work` directory. Create `Core/.work/vcpkg-downloads/` and copy `ffmpeg-ffmpeg-n7.1.2.tar.gz` there; vcpkg checks its hash. In `Core`, set `VCPKG_OVERLAY_PORTS` to the absolute path of `overlay` and `VCPKG_BINARY_SOURCES=clear` so the modified native library is rebuilt locally. Do not run the CI step that fixes these settings for an official build. Set `SHINKI_EMU_PRODUCT_VERSION` to the version in the original ZIP's `core.json`. In Windows developer PowerShell, set environment variables with `$env:NAME = 'value'`; on Linux/macOS use `export NAME=value`.
4. Build the combined cdylib with the locked dependencies, replacing `TARGET` with the exact triple:

   ```sh
   cargo build --locked --release --lib -p shinki-emu-core-shinki-emu-adv32 --target TARGET
   ```

   Android uses the NDK linker and the API 28 sysroot instead:

   ```sh
   cargo ndk --target TARGET -P 28 build --locked --release --lib -p shinki-emu-core-shinki-emu-adv32
   ```

5. On macOS and Android, FFmpeg is linked into the core; the modified library is the rebuilt `libshinki_emu_adv32.dylib` or `libshinki_emu_adv32.so` under `target/TARGET/release/` (or under your selected `CARGO_TARGET_DIR`). Check that the test marker is present in that combined binary, not only in `libavutil.a`. On macOS set the local dylib ID to `@rpath/libshinki_emu_adv32.dylib` with `install_name_tool -id` and apply `codesign --force --sign -` before testing. On Android use an Android process with the matching ABI with API 28 or later, not a host Linux loader.
6. On Windows and Linux, FFmpeg is shared. Keep the shipped `shinki_emu_adv32.dll` or `libshinki_emu_adv32.so` and replace the matching FFmpeg library set in a copy of its extracted directory. Keep the loader basenames from the original ZIP; use the release files under the selected vcpkg triplet's `bin` (Windows) or `lib` (Linux). On Linux resolve the vcpkg symlinks to their files when copying to the expected SONAMEs and restore the packaged `$ORIGIN` RUNPATH with `patchelf --set-rpath '$ORIGIN'`. Start a fresh process and check the replacement module paths.

Use an independent ABI v3 loader or a local test host for modified binaries. Check the architecture, dependency closure and `shinki_emu_query`. Official ZIPs and catalog entries remain unchanged; a locally rebuilt binary does not match their integrity hashes.


For iOS device packages, use Xcode and set `IPHONEOS_DEPLOYMENT_TARGET=16.0` before the locked build. Place the rebuilt dylib at `Frameworks/shinki.emu.adv32.framework/shinki.emu.adv32` and sign the framework and app using the app's signing procedure.

For OpenHarmony packages, use the DevEco native SDK recorded by the build and set `OHOS_SDK_NATIVE`. Use the Cargo linker, response file, and target environment from the pinned CoreKit `tools/core-ci/build_first_party_ohos.py --dry-run` plan. Apply the recorded SONAME linker argument, then reassemble and sign the HAP with the rebuilt library.
