from __future__ import annotations

import io
import logging
import re
import threading
from typing import TYPE_CHECKING, cast

from models.thread import Thread
from models.transcript import Transcript
from models.voice_signal import VoiceSignal
from models.voice_transcript import VoiceTranscript
from services.file_mapper_service import FileMapperService
from services.local_settings_service import LocalSettingsService
from services.spoken_text_service import SpokenTextService
from services.websocket import Websocket

if TYPE_CHECKING:
    from typing import Protocol

    import numpy as np

    class _KokoroModel(Protocol):
        def create(self, text: str, voice: str, speed: float, lang: str) -> "tuple[object, int]": ...

logger = logging.getLogger(__name__)


class VoiceTranscriptService:
    """TTS synthesis service — the single source of truth for Kokoro-based
    speech synthesis."""

    KOKORO_MODEL = FileMapperService.get_voice_models_path("kokoro", "kokoro-v1.0.onnx")
    KOKORO_VOICES = FileMapperService.get_voice_models_path("kokoro", "voices-v1.0.bin")

    TTS_VOICE = "af_heart"
    TTS_LANG = "en-us"

    MAX_SYNTHESIS_ATTEMPTS = 3
    SILENCE_PEAK_THRESHOLD = 0.001
    MIN_ENCODED_DURATION_RATIO = 0.9

    LOUDNESS_TARGET_LUFS = -16.0
    LOUDNESS_TOLERANCE_LU = 0.5
    LOUDNESS_MAX_PASSES = 4
    PEAK_CEILING_DBFS = -1.0
    LIMITER_LOOKAHEAD_SECONDS = 0.005
    LIMITER_RELEASE_SECONDS = 0.050

    MAX_TTS_CHUNK_CHARS = 320
    TTS_SILENCE_PAD_SECONDS = 0.15

    _TTS_SPLIT_RE = re.compile(r"(?<=[.!?,;:—])\s+")

    _kokoro: object = None
    _tts_lock = threading.Lock()
    _load_lock = threading.Lock()
    _models_loaded = False
    _models_loading = False

    _synthesize_in_flight: set[int] = set()
    _synthesize_in_flight_lock = threading.Lock()

    _instance: "VoiceTranscriptService | None" = None
    _instance_lock = threading.Lock()

    @classmethod
    def instance(cls) -> "VoiceTranscriptService":
        if cls._instance is None:
            with cls._instance_lock:
                if cls._instance is None:
                    cls._instance = cls()
        return cls._instance

    @classmethod
    def missing_model_files(cls) -> list[str]:
        if not LocalSettingsService.enabled(LocalSettingsService.VOICE_SYNTHESIS):
            return []
        expected = [cls.KOKORO_MODEL, cls.KOKORO_VOICES]
        return [p.name for p in expected if not p.is_file()]

    @classmethod
    def _build_session(cls) -> object:
        import onnxruntime as ort

        from services.onnx_session import build_session

        opts = ort.SessionOptions()
        opts.enable_cpu_mem_arena = False
        return build_session(
            cls.KOKORO_MODEL,
            sess_options=opts,
            log_prefix="[VoiceTranscript]",
        )

    @classmethod
    def ensure_loaded(cls) -> bool:
        if not LocalSettingsService.enabled(LocalSettingsService.VOICE_SYNTHESIS):
            return False
        if cls._models_loaded:
            return True

        with cls._load_lock:
            if cls._models_loaded:
                return True
            if cls._models_loading:
                return False
            cls._models_loading = True

        try:
            missing = cls.missing_model_files()
            if missing:
                logger.error("[VoiceTranscript] Kokoro model files missing: %s", missing)
                with cls._load_lock:
                    cls._models_loading = False
                return False

            from kokoro_onnx import Kokoro

            logger.info("[VoiceTranscript] Loading Kokoro TTS from %s", cls.KOKORO_MODEL)
            kokoro = Kokoro.from_session(cls._build_session(), str(cls.KOKORO_VOICES))

            with cls._load_lock:
                cls._kokoro = kokoro
                cls._models_loaded = True
                cls._models_loading = False

            logger.info("[VoiceTranscript] Kokoro loaded — accepting synthesis requests")
            return True

        except Exception as e:
            logger.error("[VoiceTranscript] Kokoro loading failed: %s", e)
            with cls._load_lock:
                cls._models_loading = False
            return False

    @property
    def is_loaded(self) -> bool:
        return type(self)._models_loaded

    @property
    def is_loading(self) -> bool:
        return type(self)._models_loading

    @classmethod
    def segment_for_tts(cls, text: str) -> list[str]:
        if not text:
            return []
        limit = cls.MAX_TTS_CHUNK_CHARS
        chunks: list[str] = []
        current = ""
        for fragment in cls._TTS_SPLIT_RE.split(text):
            fragment = fragment.strip()
            if not fragment:
                continue
            candidate = f"{current} {fragment}".strip() if current else fragment
            if len(candidate) <= limit:
                current = candidate
            else:
                if current:
                    chunks.append(current)
                if len(fragment) > limit:
                    for word in fragment.split():
                        word = word[:limit]
                        wc = f"{current} {word}".strip() if current else word
                        if len(wc) <= limit:
                            current = wc
                        else:
                            if current:
                                chunks.append(current)
                            current = word
                else:
                    current = fragment
        if current:
            chunks.append(current)
        return chunks or [text]

    @staticmethod
    def _audio_to_mp3_bytes(samples: object, sample_rate: int) -> bytes:
        import soundfile as sf

        buf = io.BytesIO()
        sf.write(buf, samples, sample_rate, format="MP3", subtype="MPEG_LAYER_III")
        buf.seek(0)
        return buf.read()

    @classmethod
    def _encoded_audio_survived(cls, audio_bytes: bytes, raw_duration: float) -> bool:
        import soundfile as sf

        try:
            decoded, rate = sf.read(io.BytesIO(audio_bytes), dtype="float32")
        except Exception:
            logger.exception("[VoiceTranscript] encoded audio does not decode")
            return False

        encoded_duration = len(decoded) / rate if rate else 0.0
        if encoded_duration < raw_duration * cls.MIN_ENCODED_DURATION_RATIO:
            logger.error(
                "[VoiceTranscript] encoded audio is truncated: %.2fs decoded from %.2fs of speech",
                encoded_duration, raw_duration,
            )
            return False
        return True

    @classmethod
    def speech_is_audible(cls, samples: object, sample_rate: int, audio_bytes: bytes) -> bool:
        import numpy as np

        samples_arr = cast("np.ndarray[tuple[int], np.dtype[np.float32]]", samples)
        return (
            len(samples_arr) > 0
            and float(np.max(np.abs(samples_arr))) > cls.SILENCE_PEAK_THRESHOLD
            and cls._encoded_audio_survived(audio_bytes, len(samples_arr) / sample_rate)
        )

    @classmethod
    def _limit(
        cls,
        samples: "np.ndarray[tuple[int], np.dtype[np.float64]]",
        sample_rate: int,
        ceiling: float,
    ) -> "np.ndarray[tuple[int], np.dtype[np.float64]]":
        import numpy as np

        look = max(1, int(round(sample_rate * cls.LIMITER_LOOKAHEAD_SECONDS)))
        release = max(1, int(round(sample_rate * cls.LIMITER_RELEASE_SECONDS)))
        padded = np.concatenate([np.abs(samples), np.zeros(look, dtype=samples.dtype)])
        envelope = np.max(np.lib.stride_tricks.sliding_window_view(padded, look + 1), axis=1)
        needed = 20.0 * np.log10(ceiling / np.maximum(envelope, ceiling))
        ramp = (-float(np.min(needed)) / release) * np.arange(needed.size, dtype=np.float64)
        gains = 10.0 ** ((np.minimum.accumulate(needed - ramp) + ramp) / 20.0)
        return samples * gains

    @classmethod
    def _level(cls, samples: object, sample_rate: int) -> object:
        import numpy as np
        import pyloudnorm as pyln

        samples_arr = cast("np.ndarray[tuple[int], np.dtype[np.float32]]", samples)
        arr = np.asarray(samples_arr, dtype=np.float64)
        meter = pyln.Meter(sample_rate)
        if sample_rate <= 0 or arr.size < meter.block_size * sample_rate:
            return samples

        ceiling = 10.0 ** (cls.PEAK_CEILING_DBFS / 20.0)
        for _ in range(cls.LOUDNESS_MAX_PASSES):
            loudness = meter.integrated_loudness(arr)
            if not np.isfinite(loudness):
                return samples
            if (
                abs(loudness - cls.LOUDNESS_TARGET_LUFS) <= cls.LOUDNESS_TOLERANCE_LU
                and float(np.max(np.abs(arr))) <= ceiling
            ):
                return arr.astype(np.float32, copy=False)
            arr = cls._limit(
                arr * 10.0 ** ((cls.LOUDNESS_TARGET_LUFS - loudness) / 20.0), sample_rate, ceiling
            )
        return arr.astype(np.float32, copy=False)

    def synthesize(self, text: str) -> tuple[object, int, bytes]:
        cls = type(self)
        cleaned = SpokenTextService.speakable(text.strip())
        if not cleaned:
            raise ValueError("Text is required")

        chunks = cls.segment_for_tts(cleaned)
        logger.info(
            "[VoiceTranscript] synthesize: len=%d chunks=%d head=%r",
            len(cleaned), len(chunks), cleaned[:80],
        )

        if not cls.ensure_loaded():
            raise RuntimeError("Kokoro model not available")

        if len(chunks) == 1:
            with cls._tts_lock:
                samples, sr = cast("_KokoroModel", cls._kokoro).create(
                    chunks[0], voice=cls.TTS_VOICE, speed=1.0, lang=cls.TTS_LANG,
                )
        else:
            import numpy as np

            all_samples: list[object] = []
            rate: int | None = None
            with cls._tts_lock:
                for i, chunk in enumerate(chunks):
                    chunk_samples, chunk_sr = cast(
                        "_KokoroModel", cls._kokoro,
                    ).create(chunk, voice=cls.TTS_VOICE, speed=1.0, lang=cls.TTS_LANG)
                    if rate is None:
                        rate = chunk_sr
                    all_samples.append(chunk_samples)
                    if i < len(chunks) - 1:
                        pad_len = int(cls.TTS_SILENCE_PAD_SECONDS * rate)
                        all_samples.append(
                            np.zeros(
                                pad_len,
                                dtype=cast(
                                    "np.ndarray[tuple[int], np.dtype[np.float32]]",
                                    chunk_samples,
                                ).dtype,
                            )
                        )
            samples = np.concatenate(
                cast("list[np.ndarray[tuple[int], np.dtype[np.float32]]]", all_samples)
            )
            if rate is None:
                raise RuntimeError("Kokoro returned no sample rate")
            sr = rate

        samples = cls._level(samples, sr)
        audio_bytes = self._audio_to_mp3_bytes(samples, sr)
        return samples, sr, audio_bytes

    def synthesize_settled(self, transcript_id: int) -> None:
        if not LocalSettingsService.enabled(LocalSettingsService.VOICE_SYNTHESIS):
            return
        cls = type(self)
        with cls._synthesize_in_flight_lock:
            if transcript_id in cls._synthesize_in_flight:
                return
            if VoiceTranscript.filter("transcript_id", transcript_id).exists():
                return
            cls._synthesize_in_flight.add(transcript_id)
        try:
            row = Transcript.get(transcript_id)
            if row is None:
                return
            text = SpokenTextService.speakable(row.content)
            thread = Thread.get(row.thread_id) if row.thread_id is not None else None
            user_id = thread.user_id if thread is not None else None

            def emit(signal: VoiceSignal) -> None:
                if user_id is None:
                    Websocket.broadcast_all(signal)
                else:
                    Websocket.send_to(user_id, signal)

            emit(VoiceSignal.pending(transcript_id))
            if not text:
                VoiceTranscript(
                    transcript_id=transcript_id, file_path=None,
                ).record()
                emit(VoiceSignal.failed(transcript_id))
                logger.error(
                    "[VoiceTranscript] synthesize_settled(%d): empty text — marking failed",
                    transcript_id,
                )
                return
            for attempt in range(1, cls.MAX_SYNTHESIS_ATTEMPTS + 1):
                try:
                    samples, sample_rate, audio_bytes = self.synthesize(text)
                    if cls.speech_is_audible(samples, sample_rate, audio_bytes):
                        file_name = f"{transcript_id}.mp3"
                        path = FileMapperService.get_voice_path(file_name)
                        path.parent.mkdir(parents=True, exist_ok=True)
                        path.write_bytes(audio_bytes)
                        VoiceTranscript(
                            transcript_id=transcript_id, file_path=file_name,
                        ).record()
                        emit(VoiceSignal.ready(transcript_id))
                        return
                    logger.error(
                        "[VoiceTranscript] synthesize_settled(%d): attempt %d/%d produced silent audio",
                        transcript_id, attempt, cls.MAX_SYNTHESIS_ATTEMPTS,
                    )
                except Exception:
                    logger.exception(
                        "[VoiceTranscript] synthesize_settled(%d): attempt %d/%d raised",
                        transcript_id, attempt, cls.MAX_SYNTHESIS_ATTEMPTS,
                    )
            VoiceTranscript(
                transcript_id=transcript_id, file_path=None,
            ).record()
            emit(VoiceSignal.failed(transcript_id))
            logger.error(
                "[VoiceTranscript] synthesize_settled(%d): all attempts exhausted — marking failed",
                transcript_id,
            )
        finally:
            with cls._synthesize_in_flight_lock:
                cls._synthesize_in_flight.discard(transcript_id)
