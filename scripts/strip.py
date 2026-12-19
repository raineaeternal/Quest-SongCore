"""Puts the library Cargo built in build, stripped, and in build/debug as it is.

`qpm2 s build` runs this with ANDROID_NDK_HOME set.
"""

import os
import shutil
import subprocess
import sys
from pathlib import Path

LIBRARY = "libsongcore.so"

root = Path(__file__).resolve().parent.parent
built = root / "target/aarch64-linux-android/release" / LIBRARY
out = root / "build"

ndk = os.environ.get("ANDROID_NDK_HOME")
if not ndk:
    sys.exit("Set ANDROID_NDK_HOME, or run this through `qpm2 s build`")
# The folder between is named after the host.
strip = next(Path(ndk).glob("toolchains/llvm/prebuilt/*/bin/llvm-strip*"), None)
if not strip:
    sys.exit(f"No llvm-strip in {ndk}")

(out / "debug").mkdir(parents=True, exist_ok=True)
shutil.copy2(built, out / "debug" / LIBRARY)
subprocess.run([strip, "--strip-all", built, "-o", out / LIBRARY], check=True)
