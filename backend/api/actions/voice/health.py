from __future__ import annotations

import threading

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.response.voice import VoiceHealthResponse
from services.local_settings_service import LocalSettingsService
from services.speech_to_text_service import get_service as stt_service
from services.voice_transcript_service import VoiceTranscriptService

_MODELS_MISSING_HINT = "Voice models are missing from this install. Reinstall Chalie to restore them."


class VoiceHealthAction(Action):
    """Readiness probe for the on-device voice models."""

    response_dto = {"get": DocumentedResponse(VoiceHealthResponse)}

    def get(self, id: int | str) -> ResponseReturnValue:
        if not self.is_create(id):
            return self.not_allowed()

        stt = stt_service()
        if not stt.available:
            return VoiceHealthResponse(
                status="unavailable",
                reason="deps_missing",
                missing=list(stt.missing_modules),
                hint=stt.install_hint,
            ).single()

        tts = VoiceTranscriptService.instance()
        if (tts.is_loaded or not LocalSettingsService.enabled(LocalSettingsService.VOICE_SYNTHESIS)) and stt.is_loaded:
            return VoiceHealthResponse(status="ok").single()
        if tts.is_loading or stt.is_loading:
            return VoiceHealthResponse(status="loading").single()

        missing = tts.missing_model_files() + stt.missing_model_files()
        if missing:
            return VoiceHealthResponse(
                status="unavailable",
                reason="models_missing",
                missing=missing,
                hint=_MODELS_MISSING_HINT,
            ).single()

        threading.Thread(target=self._warm, daemon=True).start()
        return VoiceHealthResponse(status="loading").single()

    @staticmethod
    def _warm() -> None:
        VoiceTranscriptService.instance().ensure_loaded()
        stt_service().ensure_loaded()
