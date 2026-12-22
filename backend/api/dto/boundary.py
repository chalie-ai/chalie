from __future__ import annotations

from collections.abc import Callable
from functools import wraps
from typing import Annotated, Literal, ParamSpec, TypeVar, cast, get_origin

from flask import Response, request
from flask.typing import ResponseReturnValue
from pydantic import GetCoreSchemaHandler, ValidationError
from pydantic.json_schema import JsonSchemaValue
from pydantic_core import CoreSchema, core_schema
from werkzeug.datastructures import FileStorage

from .base import DTO
from .error import Error

P = ParamSpec("P")
R = TypeVar("R")
T = TypeVar("T", bound=DTO)

Source = Literal["json", "args", "form"]

_VALIDATION_FAILED = "Validation failed"


def form_payload(dto_cls: type[DTO]) -> dict[str, object]:
    files: dict[str, object] = {}
    for name in request.files:
        field = dto_cls.model_fields.get(name)
        if field is not None and get_origin(field.annotation) is list:
            files[name] = request.files.getlist(name)
        else:
            files[name] = request.files[name]
    return {**request.form, **files}


def _read_payload(dto_cls: type[DTO], source: Source) -> object:
    if source == "json":
        return request.get_json(silent=True) or {}
    if source == "args":
        return {
            key: (values[0] if len(values) == 1 else list(values))
            for key, values in request.args.to_dict(flat=False).items()
        }
    if source == "form":
        return form_payload(dto_cls)
    raise ValueError(f"unknown expects source: {source!r}")


def _validation_body(exc: ValidationError) -> tuple[dict[str, object], int]:
    return (
        Error(
            error=_VALIDATION_FAILED,
            details=cast(
                "list[dict[str, object]]",
                [{k: v for k, v in e.items() if k != "url"} for e in exc.errors()],
            ),
        ).model_dump(mode="json"),
        422,
    )


def error(message: str, status: int) -> ResponseReturnValue:
    return Error(error=message).model_dump(mode="json"), status


def expects(
    dto_cls: type[T],
    *,
    source: Source = "json",
) -> Callable[[Callable[P, R]], Callable[P, R]]:
    def decorator(func: Callable[P, R]) -> Callable[P, R]:
        @wraps(func)
        def wrapper(*args: P.args, **kwargs: P.kwargs) -> R:
            try:
                dto = dto_cls.model_validate(_read_payload(dto_cls, source))
            except ValidationError as exc:
                return cast("R", _validation_body(exc))
            return cast("Callable[..., R]", func)(*args, **kwargs, dto=dto)

        return wrapper

    return decorator


def responds(
    dto_cls: type[DTO] | None = None,
    *,
    code: int = 200,
) -> Callable[[Callable[P, object]], Callable[P, ResponseReturnValue]]:

    def decorator(func: Callable[P, object]) -> Callable[P, ResponseReturnValue]:
        @wraps(func)
        def wrapper(*args: P.args, **kwargs: P.kwargs) -> ResponseReturnValue:
            return _dump(func(*args, **kwargs), code)

        return wrapper

    return decorator


def _dump(result: object, code: int) -> ResponseReturnValue:
    if isinstance(result, Response):
        return result
    if isinstance(result, DTO):
        return result.model_dump(mode="json"), code
    if isinstance(result, list):
        return [_dump_value(item) for item in result], code
    if result is None:
        return "", code
    if isinstance(result, (str, bytes, dict)):
        return result, code
    return cast("ResponseReturnValue", result)


def _dump_value(value: object) -> object:
    return value.model_dump(mode="json") if isinstance(value, DTO) else value


def _validate_file(value: object) -> FileStorage:
    if not isinstance(value, FileStorage):
        raise TypeError("expected an uploaded file (werkzeug FileStorage)")
    return value


class _FileStorageAnnotation:
    @classmethod
    def __get_pydantic_core_schema__(
        cls,
        source_type: object,
        handler: GetCoreSchemaHandler,
    ) -> CoreSchema:
        return core_schema.no_info_plain_validator_function(_validate_file)

    @classmethod
    def __get_pydantic_json_schema__(
        cls,
        core_schema: CoreSchema,
        handler: GetCoreSchemaHandler,
    ) -> JsonSchemaValue:
        return {"type": "string", "format": "binary"}


File = Annotated[FileStorage, _FileStorageAnnotation]
