#!/usr/bin/env bash
# Prove the published source materials can relink the static FFmpeg combination.
set -euo pipefail

archive=$1
# Share only the pinned Git/tool checkout; use fresh install and compile outputs.
export SHINKI_EMU_VCPKG_ROOT="$PWD/.work/vcpkg"
root=$(mktemp -d "${RUNNER_TEMP:?}/adv32-relink.XXXXXXXX")
trap 'rm -rf -- "$root"' EXIT
python -B -m zipfile -e "$archive" "$root/package"
materials="$root/package/licenses/ffmpeg-source"
mkdir "$root/overlay"
tar -xzf "$materials/core-source.tar.gz" -C "$root"
tar -xzf "$materials/ffmpeg-provider-source.tar.gz" -C "$root"
tar -xzf "$materials/vcpkg-ffmpeg-port.tar.gz" -C "$root/overlay"

cd "$root/Core"
mkdir -p .work/vcpkg-downloads
cp "$materials/ffmpeg-ffmpeg-n7.1.2.tar.gz" .work/vcpkg-downloads/
export VCPKG_OVERLAY_PORTS="$root/overlay" VCPKG_BINARY_SOURCES=clear
export SHINKI_EMU_WORK_ROOT="$root/Core/.work" CARGO_TARGET_DIR="$root/target"
port="$VCPKG_OVERLAY_PORTS/ffmpeg"
cat > "$port/relink-test.patch" <<'PATCH'
diff --git a/libavutil/error.c b/libavutil/error.c
--- a/libavutil/error.c
+++ b/libavutil/error.c
@@ -43,3 +43,3 @@
     { ERROR_TAG(INPUT_CHANGED),      "Input changed"                                  },
-    { ERROR_TAG(INVALIDDATA),        "Invalid data found when processing input"       },
+    { ERROR_TAG(INVALIDDATA),        "Shinki ADV32 FFmpeg relink marker"                },
     { ERROR_TAG(MUXER_NOT_FOUND),    "Muxer not found"                                },
PATCH
python -B - "$port/portfile.cmake" <<'PY'
from pathlib import Path
import sys
portfile = Path(sys.argv[1])
text = portfile.read_text(encoding="utf-8")
patch = "        0044-fix-vulkan-debug-callback-abi.patch\n"
assert text.count(patch) == 1, "expected pinned patch list"
portfile.write_text(text.replace(patch, patch + "        relink-test.patch\n"), encoding="utf-8")
PY

args=(build --locked --release --lib -p "$CORE_LIBRARY_PACKAGE")
case "$TARGET" in
  *-apple-darwin)
    cargo "${args[@]}" --target "$TARGET"
    extension=dylib
    ;;
  *-linux-android)
    cargo ndk --target "$TARGET" -P 28 "${args[@]}"
    extension=so
    ;;
  *) exit 1 ;;
esac
name="libshinki_emu_adv32.$extension"
rebuilt="$CARGO_TARGET_DIR/$TARGET/release/$name"
# Check that the edited code reached the combined core, not just libavutil.a.
python -B - "$rebuilt" "$root/package/$name" <<'PY'
from pathlib import Path
import sys
marker = b"Shinki ADV32 FFmpeg relink marker\0"
assert marker in Path(sys.argv[1]).read_bytes(), "modified FFmpeg did not reach the rebuilt core"
assert marker not in Path(sys.argv[2]).read_bytes(), "test marker escaped into the official package"
PY

if [[ "$extension" = dylib ]]; then
  install_name_tool -id "@rpath/$name" "$rebuilt"
  codesign --force --sign - "$rebuilt"
  codesign --verify --strict "$rebuilt"
  nm -gUj "$rebuilt" > "$root/exports"
  grep -Fxq _shinki_emu_query "$root/exports"
  otool -L "$rebuilt" > "$root/imports"
  if grep -Eq 'lib(av|sw)[a-z]+.*\.dylib' "$root/imports"; then exit 1; fi
else
  ndk_bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
  for image in "$root/package/$name" "$rebuilt"; do
    "$ndk_bin/llvm-nm" --dynamic --defined-only "$image" > "$root/exports"
    grep -Eq ' T shinki_emu_query$' "$root/exports"
    "$ndk_bin/llvm-readelf" --dynamic-table --program-headers --wide "$image" > "$root/imports"
    if grep -Eq 'lib(av|sw)[a-z]+.*\.so' "$root/imports"; then exit 1; fi
    # Android 16 KiB page compatibility, independent of device loading.
    awk '$1 == "LOAD" { count++; if ($NF != "0x4000") bad=1 } END { exit (!count || bad) }' "$root/imports"
  done
fi
printf 'Clean FFmpeg source rebuild and relink verified for `%s` (linked marker and ABI export).\n' \
  "$TARGET" >> "${GITHUB_STEP_SUMMARY:?}"
