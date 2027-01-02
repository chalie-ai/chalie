# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import contextlib
import os
import subprocess
import tempfile
from collections.abc import Callable
from uuid import uuid4

import imageio_ffmpeg

from exceptions import NothingEncoded
from services.tmp_storage import new_tmp_path

_STOP_POLL_S = 0.5
_EVEN_SCALE = "scale=trunc(iw/2)*2:trunc(ih/2)*2"
_AAC = ["-c:a", "aac"]


class VideoEditor:
    """Cuts and re-encodes a video on disk with the packaged ffmpeg; every result is a new mp4."""

    def __init__(self, source: str, stopped: Callable[[], bool]) -> None:
        self._source = source
        self._stopped = stopped

    def trim(self, start: float, end: float) -> str:
        return self._encode(["-ss", f"{start:.3f}", "-to", f"{end:.3f}"], [], _AAC)

    def lighten(self, fps: int | None, size: int | None, speed: float | None, mute: bool) -> str:
        filters: list[str] = []
        if speed is not None:
            filters.append(f"setpts=PTS/{speed}")
        if fps is not None:
            filters.append(f"fps={fps}")
        if size is not None:
            filters.append(
                f"scale='if(gte(iw,ih),min(iw,{size}),-2)':'if(gte(iw,ih),-2,min(ih,{size}))'"
            )
        audio = _AAC
        if mute:
            audio = ["-an"]
        elif speed is not None:
            audio = ["-filter:a", self._atempo(speed), *_AAC]
        return self._encode([], filters, audio)

    @staticmethod
    def _atempo(speed: float) -> str:
        factors: list[str] = []
        rest = speed
        while rest > 2.0 or rest < 0.5:
            factor = 2.0 if rest > 2.0 else 0.5
            factors.append(f"atempo={factor:g}")
            rest /= factor
        factors.append(f"atempo={rest:g}")
        return ",".join(factors)

    def _encode(self, cut: list[str], filters: list[str], audio: list[str]) -> str:
        output = new_tmp_path(f"video_{uuid4().hex[:8]}.mp4")
        try:
            report = self._ffmpeg(
                *cut, "-i", self._source,
                "-map", "0:v:0", "-map", "0:a:0?",
                "-vf", ",".join([*filters, _EVEN_SCALE]),
                "-c:v", "libx264", "-pix_fmt", "yuv420p", *audio,
                "-movflags", "+faststart", output,
            )
            if self._frames(report) == 0:
                raise NothingEncoded("nothing was encoded")
        except Exception:
            with contextlib.suppress(FileNotFoundError):
                os.remove(output)
            raise
        return output

    def _ffmpeg(self, *options: str) -> str:
        command = [
            self._packaged_ffmpeg(), "-hide_banner", "-nostdin", "-loglevel", "error", "-y",
            "-progress", "pipe:1", *options,
        ]
        with tempfile.TemporaryFile() as report, tempfile.TemporaryFile() as errors:
            process = subprocess.Popen(
                command, stdin=subprocess.DEVNULL, stdout=report, stderr=errors,
            )
            self._wait(process)
            if process.returncode:
                errors.seek(0)
                said = errors.read().decode(errors="replace").strip()
                raise RuntimeError(said or f"ffmpeg exited with code {process.returncode}")
            report.seek(0)
            return report.read().decode(errors="replace")

    def _wait(self, process: subprocess.Popen[bytes]) -> None:
        while process.poll() is None:
            if self._stopped():
                process.kill()
                process.wait()
                raise RuntimeError("the turn was stopped")
            with contextlib.suppress(subprocess.TimeoutExpired):
                process.wait(timeout=_STOP_POLL_S)

    @staticmethod
    def _packaged_ffmpeg() -> str:
        exe = imageio_ffmpeg.get_ffmpeg_exe()
        packaged = os.path.join(os.path.dirname(imageio_ffmpeg.__file__), "binaries")
        if os.path.dirname(os.path.realpath(exe)) != os.path.realpath(packaged):
            raise RuntimeError("the packaged ffmpeg is missing")
        return exe

    @staticmethod
    def _frames(report: str) -> int:
        for line in reversed(report.splitlines()):
            if line.startswith("frame="):
                try:
                    return int(line.split("=", 1)[1].split()[0])
                except (IndexError, ValueError):
                    return 0
        return 0
