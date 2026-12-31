# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import os
from typing import ClassVar
from urllib.parse import unquote, urlparse

import requests

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.image_preview_params_bag import ImagePreviewParamsBag
from contracts.params.param_bag import ParamBag
from services.attachment_store import AttachmentStore
from services.file_mapper_service import FileMapperService
from services.file_parser_service import FileParserService
from services.web_fetch import fetch_first_bytes
from tools.image_preview.sniff import sniff_image

_SNIFF_BYTES = 512


class ImagePreviewAbility(Ability[ImagePreviewParamsBag]):
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.url,)}
    NAME: ClassVar[str] = "image_preview"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.MEDIA
    CARD_SHOWS_TEXT: ClassVar[bool] = True

    PARAMS: ClassVar[type[ParamBag] | None] = ImagePreviewParamsBag

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "show image",
        "display image",
        "preview image",
        "show picture",
    )

    def get_summary(self) -> str:
        return (
            "Use this tool to show an image to the user. It takes a local file path "
            "or an image URL and renders the picture directly in the conversation. "
            "This is the only way the user actually "
            "SEES an image — describing one in text does not show it."
        )

    def get_examples(self) -> list[str]:
        return [
            "show me that photo",
            "display the chart you just made",
            "let me see the image you found",
            "show me what the northern lights look like",
            "put that picture in the chat",
            "show me the diagram",
        ]

    def get_search_tooltip(self) -> str:
        return "show an image to the user"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.url: {
                "type": "string",
                "description": (
                    "The image to show: either an absolute path to a file on this "
                    "machine, or a direct http(s) URL to an image."
                ),
            },
        },
        "required": [Keys.url],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: ImagePreviewParamsBag) -> ToolResult:
        source = params.url.strip()

        if source.lower().startswith(("http://", "https://")):
            if not self._loads_as_image(source):
                return ToolResult.err(
                    "That address does not load as an image.", code="not-an-image"
                )
            return self._card(source, self._url_name(source))

        resolved = self._resolve_local(source)
        if isinstance(resolved, ToolResult):
            return resolved
        path, name = resolved

        with open(path, "rb") as handle:
            head = handle.read(_SNIFF_BYTES)
        if sniff_image(head) is None:
            return ToolResult.err(
                "That file is not an image.",
                code="not-an-image",
                hint="pass a path or URL to a real image (png, jpg, gif, svg, webp)",
            )

        return self._card(f"/api/files/preview/{self._land(path)}", name)

    @staticmethod
    def _loads_as_image(url: str) -> bool:
        try:
            head = fetch_first_bytes(url, _SNIFF_BYTES)
        except (requests.RequestException, ValueError):
            return False
        return sniff_image(head) is not None

    @staticmethod
    def _card(url: str, name: str) -> ToolResult:
        return ToolResult.ok(
            f"Showed '{name}' to the user.",
            rich={"url": url, "alt": name},
        )

    @staticmethod
    def _resolve_local(source: str) -> tuple[str, str] | ToolResult:
        path = os.path.realpath(os.path.expanduser(source))
        if not os.path.isfile(path):
            return ToolResult.err(
                f"There is no file at '{source}'.",
                code="image-not-found",
                hint="pass the full path to an existing image, or an http(s) URL",
            )
        return path, os.path.basename(path)

    @staticmethod
    def _url_name(url: str) -> str:
        return os.path.basename(unquote(urlparse(url).path)) or "image"

    @staticmethod
    def _land(path: str) -> str:
        held = AttachmentStore.link_of(path)
        if held is not None:
            return held
        if not FileMapperService.validate_document_path(path):
            path = FileParserService().place(path)
        root = str(FileMapperService.get_documents_path())
        return os.path.relpath(path, root).replace(os.sep, "/")
