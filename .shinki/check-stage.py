"""Additional product checks on the staged release before CoreKit verification."""
import json
import os
from pathlib import Path

target = os.environ["CORE_TARGET"]
if os.environ["CORE_MODE"] == "standalone":
    receipt = json.loads(Path("core-artifact/receipt.json").read_bytes())
    for key in ("repo", "commit", "version"):
        if receipt[key] != os.environ["CORE_" + key.upper()]:
            raise SystemExit(f"Unexpected receipt {key}")
