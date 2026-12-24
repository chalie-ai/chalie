from __future__ import annotations

_UNITS = ("KB", "MB", "GB", "TB")


def human_size(num_bytes: int) -> str:
    size = float(num_bytes)
    step = 0
    while size >= 1024 and step < len(_UNITS):
        size /= 1024
        step += 1
    return f"{int(size)} B" if step == 0 else f"{size:.1f} {_UNITS[step - 1]}"