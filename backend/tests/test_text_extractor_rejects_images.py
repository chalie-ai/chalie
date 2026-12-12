
from pathlib import Path

import pytest

from services.text_extractor import extract_text
from tests.helpers import blank_png_bytes, ocrable_png_bytes

pytestmark = pytest.mark.unit


@pytest.mark.parametrize("name", ["x.png", "x.jpg", "x.webp", "x.gif", "x.bmp", "x.tiff"])
def test_extract_text_rejects_every_image_type(tmp_path: Path, name: str) -> None:
    p = tmp_path / name
    p.write_bytes(blank_png_bytes())

    with pytest.raises(ValueError, match="images are described, not extracted"):
        extract_text(str(p))


def test_extract_text_rejects_image_by_explicit_mime(tmp_path: Path) -> None:
    p = tmp_path / "not_really.txt"
    p.write_bytes(blank_png_bytes())

    with pytest.raises(ValueError, match="images are described, not extracted"):
        extract_text(str(p), "image/heic")


def test_image_bytes_are_never_returned_as_mojibake(tmp_path: Path) -> None:
    p = tmp_path / "invoice.png"
    p.write_bytes(ocrable_png_bytes())

    with pytest.raises(ValueError):
        extract_text(str(p), "image/heic")


def test_text_extraction_still_works(tmp_path: Path) -> None:
    p = tmp_path / "notes.txt"
    p.write_text("hello world")

    assert extract_text(str(p)) == "hello world"


