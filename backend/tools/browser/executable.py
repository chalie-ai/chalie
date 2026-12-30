# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import logging
import os
import plistlib
import shutil
import subprocess
import sys
from pathlib import Path

from services.file_mapper_service import FileMapperService

logger = logging.getLogger(__name__)

_MACOS_IDS = (
    "com.google.Chrome",
    "com.microsoft.edgemac",
    "com.brave.Browser",
    "org.chromium.Chromium",
)
_MACOS_SCRIPT = (
    "ObjC.import('AppKit'); function run(ids) { for (const id of ids) { "
    "const url = $.NSWorkspace.sharedWorkspace.URLForApplicationWithBundleIdentifier(id); "
    "if (!url.isNil()) return url.path.js; } return ''; }"
)
_OTHER_NAMES = ("google-chrome-stable", "microsoft-edge-stable", "brave-browser", "chromium")
_PATCHED_KEYS = {
    "CFBundleIdentifier": "ai.chalie.browser",
    "CrProductDirName": "Chalie Browser",
    "CFBundleName": "Chalie Browser",
    "CFBundleDisplayName": "Chalie Browser",
}
_REMOVED_KEYS = (
    "CFBundleURLTypes",
    "CFBundleDocumentTypes",
    "NSUserActivityTypes",
    "UTExportedTypeDeclarations",
    "UTImportedTypeDeclarations",
)


def find_executable() -> str:
    try:
        source = _installed_app()
        if source is not None:
            return _macos_executable(source) if sys.platform == "darwin" else source
    except (OSError, subprocess.CalledProcessError, ValueError) as e:
        raise _wrap(e) from e
    return _packaged()


def _installed_app() -> str | None:
    if sys.platform == "darwin":
        result = subprocess.run(
            ["/usr/bin/osascript", "-l", "JavaScript", "-e", _MACOS_SCRIPT, *_MACOS_IDS],
            check=True,
            capture_output=True,
            text=True,
        )
        return result.stdout.strip() or None
    for name in _OTHER_NAMES:
        found = shutil.which(name)
        if found is not None and os.path.basename(os.path.realpath(found)) != "snap":
            return found
    return None


def _packaged() -> str:
    executable = FileMapperService.get_browser_executable_path()
    if not os.access(executable, os.X_OK):
        raise RuntimeError(
            f"Headless chromium executable is missing: {executable}. "
            "Re-run the installer to download it."
        )
    return str(executable)


def _macos_executable(source: str) -> str:
    app = FileMapperService.get_browser_app_path()
    source_plist = _read_plist(Path(source) / "Contents" / "Info.plist")
    if not _copy_is_current(app, source_plist):
        _remake_copy(app, Path(source), source_plist)
    return str(app / "Contents" / "MacOS" / str(source_plist["CFBundleExecutable"]))


def _read_plist(path: Path) -> dict[str, object]:
    with open(path, "rb") as handle:
        plist: dict[str, object] = plistlib.load(handle)
        return plist


def _copy_is_current(app: Path, source_plist: dict[str, object]) -> bool:
    try:
        copy_plist = _read_plist(app / "Contents" / "Info.plist")
    except FileNotFoundError:
        return False
    return (
        copy_plist.get("CFBundleExecutable") == source_plist.get("CFBundleExecutable")
        and copy_plist.get("CFBundleVersion") == source_plist.get("CFBundleVersion")
    )


def _remake_copy(app: Path, source: Path, source_plist: dict[str, object]) -> None:
    app.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    staged = app.parent / "Chalie Browser.new.app"
    if staged.exists():
        shutil.rmtree(staged)
    _run(["/bin/cp", "-Rc", str(source), str(staged)])
    _run(["/usr/bin/xattr", "-cr", str(staged)])
    _patch_plist(staged / "Contents" / "Info.plist")
    _run(["/usr/bin/codesign", "--force", "--sign", "-", str(staged)])
    if app.exists():
        shutil.rmtree(app)
    staged.rename(app)
    logger.info("[BROWSER] copied %s version %s to %s", source, source_plist.get("CFBundleVersion"), app)


def _run(command: list[str]) -> None:
    subprocess.run(command, check=True, capture_output=True, text=True)


def _patch_plist(path: Path) -> None:
    with open(path, "rb") as handle:
        plist: dict[str, object] = plistlib.load(handle)
    plist.update(_PATCHED_KEYS)
    for key in _REMOVED_KEYS:
        plist.pop(key, None)
    with open(path, "wb") as handle:
        plistlib.dump(plist, handle)


def _wrap(e: Exception) -> RuntimeError:
    detail: object = (e.stderr or e) if isinstance(e, subprocess.CalledProcessError) else e
    return RuntimeError(f"Headless chromium executable could not start: {detail}")
