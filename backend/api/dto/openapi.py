from __future__ import annotations

from types import NoneType, UnionType
from typing import Annotated, Protocol, Union, get_args, get_origin

from flask_restx.reqparse import RequestParser
from pydantic import BaseModel
from werkzeug.datastructures import FileStorage

from .base import DTO


class _SchemaRegistrar(Protocol):
    """Structural type for the flask-restx ``Api``/``Namespace`` model-registration surface."""

    def schema_model(self, name: str, schema: dict[str, object]) -> object: ...


def _to_swagger_schema(cls: type[BaseModel]) -> dict[str, object]:
    return cls.model_json_schema(ref_template="#/definitions/{model}")


def register_dto(api: _SchemaRegistrar, *dto_classes: type[DTO]) -> None:
    for cls in dto_classes:
        schema = _to_swagger_schema(cls)
        defs = schema.pop("$defs", {})
        if isinstance(defs, dict):
            for def_name, def_schema in defs.items():
                api.schema_model(def_name, def_schema)
        api.schema_model(cls.__name__, schema)


_ERROR_ENVELOPE_NAME = "ErrorEnvelope"


def _error_envelope_schema() -> dict[str, object]:
    return {
        "type": "object",
        "properties": {
            "success": {"type": "boolean", "enum": [False]},
            "result": {"type": "array", "items": {}},
            "error": {"type": "string"},
        },
        "required": ["success", "result", "error"],
    }


def register_error_envelope(api: _SchemaRegistrar) -> str:
    api.schema_model(_ERROR_ENVELOPE_NAME, _error_envelope_schema())
    return _ERROR_ENVELOPE_NAME


_AUTH_ERROR_NAME = "AuthError"


def _auth_error_schema() -> dict[str, object]:
    return {
        "type": "object",
        "properties": {"error": {"type": "string"}},
        "required": ["error"],
    }


def register_auth_error(api: _SchemaRegistrar) -> str:
    api.schema_model(_AUTH_ERROR_NAME, _auth_error_schema())
    return _AUTH_ERROR_NAME


def _single_envelope_schema(dto_name: str) -> dict[str, object]:
    return {
        "type": "object",
        "properties": {
            "success": {"type": "boolean", "enum": [True]},
            "result": {"$ref": f"#/definitions/{dto_name}"},
        },
        "required": ["success", "result"],
    }


def _listing_envelope_schema(dto_name: str) -> dict[str, object]:
    return {
        "type": "object",
        "properties": {
            "success": {"type": "boolean", "enum": [True]},
            "result": {
                "type": "array",
                "items": {"$ref": f"#/definitions/{dto_name}"},
            },
            "pagination": {
                "type": "object",
                "properties": {
                    "page": {"type": "integer"},
                    "limit": {"type": "integer"},
                    "total": {"type": "integer"},
                },
                "required": ["page", "limit", "total"],
            },
        },
        "required": ["success", "result", "pagination"],
    }


def register_envelope(api: _SchemaRegistrar, dto_cls: type[DTO], *, listing: bool) -> str:
    suffix = "ListingEnvelope" if listing else "Envelope"
    name = f"{dto_cls.__name__}{suffix}"
    schema = _listing_envelope_schema(dto_cls.__name__) if listing else _single_envelope_schema(dto_cls.__name__)
    api.schema_model(name, schema)
    return name


def _field_type(annotation: object) -> object:
    if get_origin(annotation) in (Annotated, Union, UnionType, list):
        return _field_type(next(arg for arg in get_args(annotation) if arg is not NoneType))
    return annotation


def form_parser(dto_cls: type[DTO]) -> RequestParser:
    parser = RequestParser()
    for name, field in dto_cls.model_fields.items():
        field_type = _field_type(field.annotation)
        parser.add_argument(
            name,
            type=field_type,
            location="files" if field_type is FileStorage else "form",
            required=field.is_required(),
            help=field.description,
        )
    return parser
