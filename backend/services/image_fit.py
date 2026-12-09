from __future__ import annotations

from uuid import uuid4

from PIL import Image, ImageOps

from services.tmp_storage import new_tmp_path

MAX_SIDE = 1000


def save_fitted(img: Image.Image) -> str:
    img.thumbnail((MAX_SIDE, MAX_SIDE))
    path = new_tmp_path(f"fit_{uuid4().hex[:8]}.png")
    img.save(path, "PNG")
    return path


def fit(path: str) -> str:
    with Image.open(path) as img:
        if img.width <= MAX_SIDE and img.height <= MAX_SIDE:
            return path
        transposed = ImageOps.exif_transpose(img)
        if transposed is not None:
            img = transposed
        return save_fitted(img)
