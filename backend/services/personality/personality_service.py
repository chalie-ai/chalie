import json
import logging
from typing import cast

from models.user import User
from services.file_mapper_service import FileMapperService

logger = logging.getLogger(__name__)

NEUTRAL: tuple[int, int, int, int, int] = (0, 0, 0, 0, 0)
SLIDER_ORDER = ('warmth', 'mood', 'expressiveness', 'curiosity', 'humor')
_VOICES_PATH = str(FileMapperService.get_backend_path("services", "personality", "voices.jsonl"))


class PersonalityService:
    """Per-account 5-axis personality tuples backed by users.personality."""

    def __init__(self) -> None:
        self._index = self._load_index()
        self._voices: dict[int, str] = {}
        self._tuples: dict[int, tuple[int, int, int, int, int]] = {}

    def get_voice(self, user_id: int) -> str:
        if (voice := self._voices.get(user_id)) is not None:
            return voice
        tup = self.get_tuple(user_id)
        voice = self._index.get(tup) or self._index.get(NEUTRAL, "Engage naturally as a peer.")
        self._voices[user_id] = voice
        return voice

    def get_tuple(self, user_id: int) -> tuple[int, int, int, int, int]:
        if (tup := self._tuples.get(user_id)) is not None:
            return tup
        tup = self._read_tuple(user_id)
        self._tuples[user_id] = tup
        return tup

    def set_tuple(self, user_id: int, tup: tuple[int, int, int, int, int]) -> str:
        if len(tup) != 5 or any(v not in range(-2, 3) for v in tup):
            raise ValueError(f"Invalid personality tuple: {tup}")
        User.update(user_id, personality=json.dumps(list(tup)))
        self._tuples[user_id] = tup
        voice = self._index.get(tup) or self._index.get(NEUTRAL, "Engage naturally as a peer.")
        self._voices[user_id] = voice
        return voice

    def invalidate(self) -> None:
        self._voices.clear()
        self._tuples.clear()

    def voice_for(self, tup: tuple[int, int, int, int, int]) -> str:
        return self._index.get(tup) or self._index.get(
            NEUTRAL, "Engage naturally as a peer.",
        )

    def _read_tuple(self, user_id: int) -> tuple[int, int, int, int, int]:
        try:
            user = User.get(user_id)
            raw = user.personality if user is not None else None
            if raw:
                parsed = json.loads(raw)
                if isinstance(parsed, list) and len(parsed) == 5:
                    return cast("tuple[int, int, int, int, int]", tuple(int(v) for v in parsed))
        except Exception:
            pass
        return NEUTRAL

    @staticmethod
    def _load_index() -> dict[tuple[int, int, int, int, int], str]:
        index: dict[tuple[int, int, int, int, int], str] = {}
        try:
            with open(_VOICES_PATH, 'r', encoding='utf-8') as fh:
                for raw in fh:
                    raw = raw.strip()
                    if raw:
                        obj = json.loads(raw)
                        tup = tuple(obj['tuple'])
                        if len(tup) == 5:
                            index[tup] = obj['voice']
            logger.info("[PERSONALITY] Loaded %d voices", len(index))
        except Exception as exc:
            logger.warning("[PERSONALITY] Failed to load voices.jsonl: %s", exc)
        return index


personality_service = PersonalityService()