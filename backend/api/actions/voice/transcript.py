from __future__ import annotations

import logging
import threading
from typing import ClassVar, cast

from flask import Response as FlaskResponse, g
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.response.voice import VoiceStateResponse
from exceptions import NotFoundError
from models.transcript import Transcript
from models.voice_transcript import VoiceTranscript
from services.file_mapper_service import FileMapperService
from services.local_settings_service import LocalSettingsService
from services.voice_transcript_service import VoiceTranscriptService

logger = logging.getLogger(__name__)


class VoiceTranscriptAction(Action):
    """Plays back one transcript row's pre-synthesized speech, or starts synthesis once."""

    id_type: ClassVar[type[int] | type[str]] = int
    response_dto = {
        "get": DocumentedResponse(
            VoiceStateResponse,
            extras=(
                (200, "Pre-synthesized speech (audio/mpeg)"),
                (202, "Synthesis started or still running"),
                (409, "Synthesis failed for this transcript row"),
            ),
        )
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        if self.is_create(id):
            return self.not_allowed()

        transcript_id = cast("int", id)
        if not Transcript.owned(transcript_id, cast(int, g.user_id)):
            raise NotFoundError("No speech for this message")

        row = VoiceTranscript.filter("transcript_id", transcript_id).first()

        if row is not None and row.file_path is not None:
            path = FileMapperService.get_voice_path(row.file_path)
            if not path.exists():
                logger.error(
                    "[Voice] transcript %d claims audio at %s but the file is gone",
                    transcript_id, path,
                )
                return VoiceStateResponse(state="failed").single(), 409
            audio_bytes = path.read_bytes()
            mimetype = "audio/mpeg" if path.suffix == ".mp3" else "audio/wav"
            return FlaskResponse(
                audio_bytes,
                mimetype=mimetype,
                headers={
                    "Content-Length": str(len(audio_bytes)),
                    "Cache-Control": "public, max-age=31536000, immutable",
                },
            )

        if row is not None:
            return VoiceStateResponse(state="failed").single(), 409

        transcript = Transcript.get(transcript_id)
        if transcript is None or transcript.role != "assistant" or not transcript.settled:
            raise NotFoundError("No speech for this message")

        if not LocalSettingsService.enabled(LocalSettingsService.VOICE_SYNTHESIS):
            return VoiceStateResponse(state="failed").single(), 409

        threading.Thread(
            target=VoiceTranscriptService.instance().synthesize_settled,
            args=(transcript_id,),
            daemon=True,
        ).start()
        return VoiceStateResponse(state="pending").single(), 202
