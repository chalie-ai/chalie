from __future__ import annotations

import logging
import os
import re
import shutil
import uuid

from werkzeug.datastructures import FileStorage

from services.file_mapper_service import FileMapperService
from services.filename_utils import safe_filename

logger = logging.getLogger(__name__)

_ROOT = "attachments"
_INCOMING = "incoming"
_STAGED_PREFIX = re.compile(r"^[0-9a-f]{8}_")
_UNNAMED = "unnamed_file"


class AttachmentStore:
    """Where a thread's chat attachments live, and how their stored links resolve."""

    @classmethod
    def hold(cls, upload: FileStorage) -> str:
        name = f"{uuid.uuid4().hex[:8]}_{safe_filename(upload.filename or '') or _UNNAMED}"
        folder = FileMapperService.get_attachments_path() / _INCOMING
        os.makedirs(folder, exist_ok=True)
        target = folder / name
        try:
            upload.save(target)
        except Exception:
            if os.path.exists(target):
                os.remove(target)
            raise
        return f"{_ROOT}/{_INCOMING}/{name}"

    @classmethod
    def is_held(cls, link: str) -> bool:
        return link.startswith(f"{_ROOT}/{_INCOMING}/")

    @classmethod
    def display_name(cls, link: str) -> str:
        base = os.path.basename(link)
        if not cls.is_held(link):
            return base
        return _STAGED_PREFIX.sub("", base)

    @classmethod
    def drop_held(cls, links: list[str]) -> None:
        for link in links:
            if not cls.is_held(link):
                continue
            path = os.path.realpath(str(FileMapperService.get_data_path(link)))
            try:
                os.remove(path)
            except FileNotFoundError:
                continue
            except OSError:
                logger.warning("[AttachmentStore] could not remove a held attachment: %s", link)

    @classmethod
    def place(cls, thread_id: int, link: str) -> str:
        if not cls.is_held(link):
            return link
        source = os.path.realpath(str(FileMapperService.get_data_path(link)))
        if not os.path.exists(source):
            raise FileNotFoundError(f"held attachment is gone: {link}")
        folder = str(FileMapperService.get_thread_attachment_dir(thread_id))
        os.makedirs(folder, exist_ok=True)
        name = safe_filename(cls.display_name(link)) or _UNNAMED
        stem, ext = os.path.splitext(name)
        target = os.path.join(folder, name)
        counter = 1
        while os.path.exists(target):
            target = os.path.join(folder, f"{stem}_{counter}{ext}")
            counter += 1
        os.replace(source, target)
        return f"{_ROOT}/{thread_id}/{os.path.basename(target)}"

    @classmethod
    def unplace(cls, held: str, filed: str) -> None:
        source = os.path.realpath(str(FileMapperService.get_data_path(filed)))
        if not os.path.exists(source):
            return
        folder = FileMapperService.get_attachments_path() / _INCOMING
        try:
            os.makedirs(folder, exist_ok=True)
            os.replace(source, os.path.join(str(folder), os.path.basename(held)))
        except OSError:
            logger.warning("[AttachmentStore] could not restore a held attachment: %s", held)

    @classmethod
    def locate(cls, link: str) -> tuple[str, int | None]:
        head, _, tail = link.partition("/")
        under_attachments = head == _ROOT
        if under_attachments:
            root = str(FileMapperService.get_attachments_path())
            relative = tail
        else:
            root = str(FileMapperService.get_documents_path())
            relative = link
        base = os.path.realpath(root)
        real = os.path.realpath(os.path.join(base, relative))
        if not cls._under(base, real):
            raise ValueError(f"attachment link escapes its root: {link}")
        if not under_attachments:
            return real, None
        folder = cls._thread_folder(real, base)
        if folder is None:
            raise ValueError(f"attachment link is not inside a thread folder: {link}")
        return real, int(folder)

    @classmethod
    def link_of(cls, path: str) -> str | None:
        real = os.path.realpath(path)
        if not os.path.isfile(real):
            return None
        base = os.path.realpath(str(FileMapperService.get_attachments_path()))
        if cls._thread_folder(real, base) is None:
            return None
        return f"{_ROOT}/{os.path.relpath(real, base).replace(os.sep, '/')}"

    @classmethod
    def _under(cls, base: str, real: str) -> bool:
        return real == base or real.startswith(base + os.sep)

    @classmethod
    def _thread_folder(cls, real: str, base: str) -> str | None:
        if real == base or not cls._under(base, real):
            return None
        folder = os.path.relpath(real, base).split(os.sep)[0]
        return folder if folder.isdigit() else None

    @classmethod
    def remove_thread_folders(cls, thread_row_ids: list[int]) -> None:
        for thread_id in thread_row_ids:
            folder = FileMapperService.get_thread_attachment_dir(thread_id)
            try:
                shutil.rmtree(folder)
            except FileNotFoundError:
                continue
            except OSError:
                logger.warning("[AttachmentStore] could not remove attachment folder: %s", folder)