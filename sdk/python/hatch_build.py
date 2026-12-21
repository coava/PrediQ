import os
import subprocess
from pathlib import Path

from hatchling.builders.hooks.plugin.interface import BuildHookInterface


class NativeBuild(BuildHookInterface):
    def initialize(self, version, build_data):
        root = Path(self.root).resolve().parents[1]
        target = root / os.environ.get("CARGO_TARGET_DIR", "target")
        # Keep the builder's home folder out of the library. Package.props uses the same flag.
        env = dict(os.environ, CARGO_ENCODED_RUSTFLAGS=f"--remap-path-prefix={Path.home()}=~")
        subprocess.run(["cargo", "build", "--release", "--locked", "-p", "prediq-native"],
                       cwd=root, check=True, env=env)
        build_data["pure_python"] = False
        build_data["tag"] = "py3-none-win_amd64"
        build_data["force_include"] = {
            str(root / "browser-runtime/evaluate.js"): "prediq/evaluate.js",
            str(root / "browser-runtime/playwright.js"): "prediq/playwright.js",
            str(target / "release/prediq_native.dll"): "prediq/prediq_native.dll",
            str(root / "protocol/query-v1.schema.json"): "prediq/query-v1.schema.json",
        }
