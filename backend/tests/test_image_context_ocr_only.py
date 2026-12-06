import sqlite3

import pytest

from services import image_context_service
from tests.helpers import blank_png_bytes

pytestmark = pytest.mark.unit


def test_analyze_reads_nothing_from_a_textless_image(db: sqlite3.Connection) -> None:
    result = image_context_service.analyze(blank_png_bytes())

    assert result["ocr_text"] == ""
    assert result["has_text"] is False
    assert result["error"] is None
