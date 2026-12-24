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


class VideoEditor:
    """Cuts and re-encodes a video on disk with the packaged ffmpeg; every result is a new mp4."""

    def __init__(self, source: str, stopped: Callable[[], bool]) -> None:
        self._source = source
        self._stopped = stopped

    def trim(self, start: float, end: float) -> str:
        return self._encode(["-ss", f"{start:.3f}", "-to", f"{end:.3f}"], [], [])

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
        audio_options: list[str] = []
        if mute:
            audio_options = ["-an"]
        elif speed is not None:
            audio_options = ["-filter:a", self._atempo(speed)]
        return self._encode([], filters, audio_options)

    @staticmethod
    def _atempo(speed: float) -> str:
        factors: list[str] = []
        rest = speed
        while rest > 2.0 or 0.0 < rest < 0.5:
            factor = 2.0 if rest > 2.0 else 0.5
            factors.append(f"atempo={factor:g}")
            rest /= factor
        factors.append(f"atempo={rest:g}")
        return ",".join(factors)

    def _encode(
        self,
        input_options: list[str],
        video_filters: list[str],
        audio_options: list[str],
    ) -> str:
        output = new_tmp_path(f"video_{uuid4().hex[:8]}.mp4")
        filters = [*video_filters, _EVEN_SCALE]
        audio: list[str] = audio_options if audio_options == ["-an"] else [
            *audio_options,
            "-c:a",
            "aac",
        ]
        with tempfile.NamedTemporaryFile(
            mode="w+", encoding="utf-8", errors="replace",
        ) as progress:
            args = [
                self._ffmpeg(),
                "-hide_banner",
                "-nostdin",
                "-loglevel",
                "error",
                "-y",
                "-progress",
                progress.name,
                *input_options,
                "-i",
                self._source,
                "-map",
                "0:v:0",
                "-map",
                "0:a:0?",
                "-vf",
                ",".join(filters),
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                *audio,
                "-movflags",
                "+faststart",
                output,
            ]
            with tempfile.TemporaryFile() as stderr:
                proc = subprocess.Popen(
                    args,
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.DEVNULL,
                    stderr=stderr,
                )
                while True:
                    try:
                        proc.wait(timeout=_STOP_POLL_S)
                        break
                    except subprocess.TimeoutExpired:
                        if self._stopped():
                            proc.kill()
                            proc.wait()
                            self._discard(output)
                            raise RuntimeError("the turn was stopped")
                code = proc.returncode
                if code:
                    stderr.seek(0)
                    said = stderr.read().decode(errors="replace").strip()
                    self._discard(output)
                    raise RuntimeError(said or f"ffmpeg exited with code {code}")
            progress.seek(0)
            if self._frames(progress.read()) == 0:
                self._discard(output)
                raise NothingEncoded("nothing was encoded")
        return output

    @staticmethod
    def _ffmpeg() -> str:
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

    @staticmethod
    def _discard(path: str) -> None:
        with contextlib.suppress(FileNotFoundError):
            os.remove(path)
