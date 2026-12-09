from __future__ import annotations

from uuid import uuid4

from PIL import Image, ImageOps

from services.tmp_storage import new_tmp_path

MAX_SIDE = 1000

_ALPHA_MODES = frozenset({"RGBA", "LA", "PA"})
_ORIENTATION = 0x0112


def save_fitted(img: Image.Image) -> str:
    img.thumbnail((MAX_SIDE, MAX_SIDE))
    path = new_tmp_path(f"fit_{uuid4().hex[:8]}.png")
    img.save(path, "PNG")
    return path


def _rotated(img: Image.Image) -> bool:
    return img.getexif().get(_ORIENTATION, 1) not in (None, 1)


def _oriented(img: Image.Image) -> Image.Image:
    transposed = ImageOps.exif_transpose(img) if _rotated(img) else img
    return img if transposed is None else transposed


def open_canvas(path: str) -> Image.Image:
    with Image.open(path) as opened:
        alpha = opened.mode in _ALPHA_MODES or "transparency" in opened.info
        return _oriented(opened).convert("RGBA" if alpha else "RGB")


def fit(path: str) -> str:
    with Image.open(path) as img:
        if _rotated(img):
            return save_fitted(_oriented(img))
        if img.width <= MAX_SIDE and img.height <= MAX_SIDE:
            return path
        return save_fitted(img)
