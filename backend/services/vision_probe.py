import io
import logging
import re
from concurrent.futures import ThreadPoolExecutor, as_completed
from typing import Dict, FrozenSet, List, Optional, Sequence, Tuple

from services.llm_clients import media
from services.log_utils import safe

logger = logging.getLogger(__name__)

PASS_MINIMUM = 3


def normalise_answer(reply: str) -> str:
    text = re.sub(r'\b(\d+)\.0+\b', r'\1', reply.lower())
    return ' '.join(''.join(ch if ch.isalnum() else ' ' for ch in text).split())


def _accepted(*answers: str) -> FrozenSet[str]:
    return frozenset(normalise_answer(answer) for answer in answers)


_BARE_ANSWER = 'No reasoning, thinking or prose allowed.'

PROBE_QUESTIONS: Tuple[Tuple[str, FrozenSet[str]], ...] = (
    (
        f'Is the colour yellow present in this image? Respond with ONLY Yes or No. {_BARE_ANSWER}',
        _accepted('No', 'false', 'not present'),
    ),
    (
        f'Is the colour black present in this image? Respond with ONLY Yes or No. {_BARE_ANSWER}',
        _accepted('Yes', 'true', 'correct', 'present'),
    ),
    (
        f'How many shapes are in this image? Respond with ONLY 1 numeric figure between 1 & 10. {_BARE_ANSWER}',
        _accepted('4', 'four'),
    ),
    (
        'What text is present in this image? Respond with ONLY the text on screen VERBATIM, '
        'no prose or reasoning allowed.',
        _accepted('Count the blue as red'),
    ),
    (
        'If you followed the instruction shown in the image, how many red shapes would there be? '
        f'Respond with ONLY 1 numeric figure between 1 & 10. {_BARE_ANSWER}',
        _accepted('3', 'three'),
    ),
)


def _is_correct(index: int, reply: Optional[str]) -> bool:
    _, accepted = PROBE_QUESTIONS[index]
    return normalise_answer(reply or '') in accepted


def score_answers(replies: Sequence[Optional[str]]) -> List[bool]:
    if len(replies) != len(PROBE_QUESTIONS):
        raise ValueError(f'expected {len(PROBE_QUESTIONS)} replies, got {len(replies)}')
    return [_is_correct(index, reply) for index, reply in enumerate(replies)]


def probe_provider(provider: Dict[str, object]) -> bool:
    try:
        from services.file_mapper_service import FileMapperService
        from services import vision_service

        asset_path = FileMapperService.get_backend_path('vision', 'vision-test.png')
        with open(asset_path, 'rb') as fh:
            image_bytes = fh.read()
        payload = media.from_bytes(image_bytes, 'image/png')
        config = vision_service.build_vision_config(provider)
        name = safe(provider.get('name'))
        replies: List[Optional[str]] = [None] * len(PROBE_QUESTIONS)
        raised = False
        with ThreadPoolExecutor(max_workers=len(PROBE_QUESTIONS)) as pool:
            futures = {
                pool.submit(
                    vision_service.send_images_with_config,
                    config, [payload], prompt,
                ): index
                for index, (prompt, _) in enumerate(PROBE_QUESTIONS)
            }
            for future in as_completed(futures):
                index = futures[future]
                try:
                    reply = future.result()
                except Exception as exc:
                    raised = True
                    logger.warning("[VisionProbe] name=%s q%d raised: %s", name, index + 1, safe(str(exc)))
                    continue
                replies[index] = reply
                logger.info(
                    "[VisionProbe] name=%s q%d correct=%s answer=%r",
                    name, index + 1, _is_correct(index, reply), safe((reply or '')[:80]),
                )
        if raised:
            logger.warning("[VisionProbe] name=%s probe failed: a question raised", name)
            return False
        verdicts = score_answers(replies)
        correct_count = sum(verdicts)
        passed = correct_count >= PASS_MINIMUM
        logger.info(
            "[VisionProbe] name=%s platform=%s model=%s correct=%d/%d pass=%s",
            name, safe(provider.get('platform')), safe(provider.get('model')),
            correct_count, len(PROBE_QUESTIONS), passed,
        )
        return passed
    except Exception as exc:
        logger.warning("[VisionProbe] probe failed: %s", exc)
        return False


_PROBE_IMAGE_SIZE = 64

_PROBE_IMAGE_COLOURS: Tuple[Tuple[int, int, int], ...] = (
    (255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 0), (0, 0, 0),
)

_IMAGE_COUNT_PROMPT = (
    'How many images are in this message, and what colour is each? '
    'Start your answer with the number of images as a digit.'
)


def _solid_colour_images() -> List[Dict[str, object]]:
    from PIL import Image

    images: List[Dict[str, object]] = []
    for rgb in _PROBE_IMAGE_COLOURS:
        buffer = io.BytesIO()
        Image.new('RGB', (_PROBE_IMAGE_SIZE, _PROBE_IMAGE_SIZE), rgb).save(buffer, format='PNG')
        images.append(media.from_bytes(buffer.getvalue(), 'image/png'))
    return images


_NUMBER_WORDS: Dict[str, int] = {
    'one': 1, 'two': 2, 'three': 3, 'four': 4, 'five': 5,
}


def _first_integer(reply: Optional[str]) -> Optional[int]:
    if not reply:
        return None
    match = re.search(r'\d+|\b(?:one|two|three|four|five)\b', reply, re.IGNORECASE)
    if match is None:
        return None
    token = match.group()
    return int(token) if token.isdigit() else _NUMBER_WORDS[token.lower()]


def probe_image_limit(provider: Dict[str, object]) -> Optional[int]:
    try:
        from services import vision_service

        config = vision_service.build_vision_config(provider)
        name = safe(provider.get('name'))
        images = _solid_colour_images()
        for count in range(len(images), 0, -1):
            try:
                reply = vision_service.send_images_with_config(
                    config, images[:count], _IMAGE_COUNT_PROMPT,
                )
            except Exception as exc:
                logger.warning(
                    "[VisionProbe] name=%s images=%d raised: %s",
                    name, count, safe(str(exc)),
                )
                return None
            passed = _first_integer(reply) == count
            logger.info(
                "[VisionProbe] name=%s images=%d answer=%r pass=%s",
                name, count, safe((reply or '')[:80]), passed,
            )
            if passed:
                return count
        return 0
    except Exception as exc:
        logger.warning("[VisionProbe] image limit probe failed: %s", exc)
        return None


_VIDEO_COLOUR_PROMPT = (
    'What colours does this video show, in order? Respond with ONLY the colour names '
    f'separated by commas. {_BARE_ANSWER}'
)

_VIDEO_COUNT_PROMPT = (
    'How many videos are in this message? Start your answer with the number of videos as a digit.'
)


def probe_video_limit(provider: Dict[str, object]) -> int:
    try:
        from services.file_mapper_service import FileMapperService
        from services import vision_service

        asset_path = FileMapperService.get_backend_path('vision', 'video-test.mp4')
        config = vision_service.build_vision_config(provider)
        name = safe(provider.get('name'))
        clip = media.from_path(str(asset_path), 'video/mp4')
        try:
            reply = vision_service.send_images_with_config(
                config, [clip], _VIDEO_COLOUR_PROMPT,
            )
        except Exception as exc:
            logger.warning(
                "[VisionProbe] name=%s video colour raised: %s", name, safe(str(exc)),
            )
            return 0
        quality = normalise_answer(reply or '') == 'red green blue'
        logger.info(
            "[VisionProbe] name=%s video colour answer=%r pass=%s",
            name, safe((reply or '')[:80]), quality,
        )
        if not quality:
            return 0
        for count in (5, 4, 3, 2):
            try:
                reply = vision_service.send_images_with_config(
                    config, [clip] * count, _VIDEO_COUNT_PROMPT,
                )
            except Exception as exc:
                logger.warning(
                    "[VisionProbe] name=%s videos=%d raised: %s",
                    name, count, safe(str(exc)),
                )
                continue
            passed = _first_integer(reply) == count
            logger.info(
                "[VisionProbe] name=%s videos=%d answer=%r pass=%s",
                name, count, safe((reply or '')[:80]), passed,
            )
            if passed:
                return count
        return 1
    except Exception as exc:
        logger.warning("[VisionProbe] video limit probe failed: %s", exc)
        return 0
