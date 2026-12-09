import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from ffmpeg_source import read_ffmpeg_report, vcpkg_paths


class SourceBundlePaths(unittest.TestCase):
    def test_follows_cargo_report_when_packaging_outside_the_checkout(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            work = root / "producer/.work"
            provider = root / "CoreKit"
            triplet = "x64-linux-dynamic"
            prefix = work / "vcpkg-installs" / f"{triplet}-1234" / "installed" / triplet
            cargo_out = root / "cargo-out"
            cargo_out.mkdir()
            notice = prefix / "share/ffmpeg/copyright"
            (cargo_out / "native-inputs.json").write_text(json.dumps({
                "licenses": [{"dest": "licenses/ffmpeg/copyright", "source": str(notice)}],
            }), encoding="utf-8")
            package = "path+file:///fixture#shinki-emu-ffmpeg@0.1.0"
            messages = root / "runner-temp/package/cargo.jsonl"
            messages.parent.mkdir(parents=True)
            messages.write_text("\n".join(json.dumps(row) for row in [
                {"reason": "compiler-artifact", "package_id": package,
                 "target": {"name": "shinki_emu_ffmpeg"},
                 "manifest_path": str(provider / "ffmpeg/Cargo.toml")},
                {"reason": "build-script-executed", "package_id": package, "out_dir": str(cargo_out)},
                {"reason": "build-finished", "success": True},
            ]), encoding="utf-8")

            installed, _ = read_ffmpeg_report(messages, provider, "", "", triplet)
            downloads = work / "vcpkg-downloads"
            with patch.dict(os.environ, {"SHINKI_EMU_VCPKG_ROOT": ""}):
                self.assertEqual(vcpkg_paths(installed), (work / "vcpkg", downloads))
            with patch.dict(os.environ, {"SHINKI_EMU_VCPKG_ROOT": "../shared-vcpkg"}):
                self.assertEqual(vcpkg_paths(installed), (root / "shared-vcpkg", downloads))


if __name__ == "__main__":
    unittest.main()
