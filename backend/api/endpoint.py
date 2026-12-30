from __future__ import annotations

from abc import ABC
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from typing import ClassVar

from flask import g, request
from flask.typing import ResponseReturnValue
from flask_restx import Namespace, Resource
from pydantic import ValidationError

from exceptions import EndpointError, ForbiddenError, NotFoundError
from .auth import require_auth, require_auth_url_token, require_master
from .dto.boundary import form_payload
from .dto.openapi import form_parser, register_auth_error, register_dto, register_envelope, register_error_envelope
from .request import Request
from .response import Response

_DECLARABLE_HANDLERS = frozenset({"get_all", "get", "post", "delete"})


@dataclass(frozen=True)
class DocumentedResponse:
    """Declares one handler's documented success shape for the swagger bridge."""

    dto: type[Response] | None = None
    listing: bool = False
    extras: tuple[tuple[int, str], ...] = ()
    not_found: bool = True


class Endpoint(ABC):
    """Base for every CRUD endpoint group; subclasses hold controller logic only."""

    id_type: ClassVar[type[int] | type[str]] = str

    request_dto: ClassVar[type[Request] | None] = None

    request_multipart: ClassVar[bool] = False

    max_limit: ClassVar[int] = 100

    max_content_length: ClassVar[int | None] = None

    owner_only_methods: ClassVar[frozenset[str]] = frozenset()

    url_token_auth: ClassVar[bool] = False

    master_only: ClassVar[bool] = False

    _post_may_create: ClassVar[bool] = True

    response_dto: ClassVar[Mapping[str, DocumentedResponse]] = {}

    def __init__(self, slug: str) -> None:
        self.slug = slug

    def get_all(self, page: int = 1, limit: int = 20) -> ResponseReturnValue:
        return self.not_allowed()

    def get(self, id: int | str) -> ResponseReturnValue:
        return self.not_allowed()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        return self.not_allowed()

    def delete(self, id: int | str) -> ResponseReturnValue:
        return self.not_allowed()

    def not_allowed(self) -> ResponseReturnValue:
        return Response.failure("Method not allowed"), 405

    def is_create(self, id: int | str) -> bool:
        return id in (-1, "-1")

    def require_create_sentinel(self, id: int | str) -> None:
        if not self.is_create(id):
            raise NotFoundError("Not found")

    def namespace(self) -> Namespace:
        ns = Namespace(
            self.slug,
            path=f"/api/{self.slug}",
            description=f"{self.slug} endpoint group",
        )
        endpoint = self
        if self.master_only:
            auth = require_master
        elif self.url_token_auth:
            auth = require_auth_url_token
        else:
            auth = require_auth

        class AllResource(Resource):
            """Generated listing route: GET /api/{slug}/all (other verbs 405 enveloped)."""

            @auth
            def get(self) -> ResponseReturnValue:
                return endpoint._handle_all()

            @auth
            def post(self) -> ResponseReturnValue:
                return endpoint.not_allowed()

            @auth
            def put(self) -> ResponseReturnValue:
                return endpoint.not_allowed()

            @auth
            def delete(self) -> ResponseReturnValue:
                return endpoint.not_allowed()

        class ItemResource(Resource):
            """Generated item routes: GET/POST/DELETE /api/{slug}/<id>."""

            @auth
            def get(self, id: str) -> ResponseReturnValue:
                return endpoint._handle_get(id)

            @auth
            def post(self, id: str) -> ResponseReturnValue:
                return endpoint._handle_post(id)

            @auth
            def put(self, id: str) -> ResponseReturnValue:
                return endpoint.not_allowed()

            @auth
            def delete(self, id: str) -> ResponseReturnValue:
                return endpoint._handle_delete(id)

        ns.route("/all", endpoint=f"{self.slug}_all")(AllResource)
        ns.route("/<string:id>", endpoint=f"{self.slug}_item")(ItemResource)
        self._document(
            ns,
            [
                (AllResource, {"get": "get_all", "post": None, "put": None, "delete": None}),
                (ItemResource, {"get": "get", "post": "post", "put": None, "delete": "delete"}),
            ],
        )
        return ns

    def _document(
        self,
        ns: Namespace,
        resources: Sequence[tuple[type[Resource], Mapping[str, str | None]]],
    ) -> None:
        for declared_handler in self.response_dto:
            if (
                declared_handler not in _DECLARABLE_HANDLERS
                or getattr(type(self), declared_handler) is getattr(Endpoint, declared_handler)
            ):
                raise ValueError(
                    f"{type(self).__name__}.response_dto declares {declared_handler!r}, which this "
                    "class does not override — a declaration that can never render is a bug, "
                    "not a default"
                )

        if self.request_dto is not None and not self.request_multipart:
            register_dto(ns, self.request_dto)

        dto_classes: list[type[Response]] = []
        seen: set[str] = set()
        for doc in self.response_dto.values():
            if doc.dto is not None and doc.dto.__name__ not in seen:
                dto_classes.append(doc.dto)
                seen.add(doc.dto.__name__)
        if dto_classes:
            register_dto(ns, *dto_classes)

        error_model = ns.models[register_error_envelope(ns)]
        auth_error_model = ns.models[register_auth_error(ns)]

        for resource, verb_map in resources:
            for http_verb, handler_name in verb_map.items():
                self._document_method(ns, resource, http_verb, handler_name, error_model, auth_error_model)

    def _document_method(
        self,
        ns: Namespace,
        resource: type[Resource],
        http_verb: str,
        handler_name: str | None,
        error_model: object,
        auth_error_model: object,
    ) -> None:
        func = getattr(resource, http_verb)
        func = ns.response(401, "Authentication required", model=auth_error_model)(func)

        if handler_name is None or getattr(type(self), handler_name) is getattr(Endpoint, handler_name):
            setattr(resource, http_verb, ns.response(405, "Method not allowed", model=error_model)(func))
            return

        func = ns.response(400, "Invalid request", model=error_model)(func)
        func = ns.response(403, "Forbidden", model=error_model)(func)

        doc = self.response_dto.get(handler_name)
        if handler_name in ("get", "delete") and (doc is None or doc.not_found):
            func = ns.response(404, "Not found", model=error_model)(func)
        if handler_name == "post" and self.request_dto is not None:
            expect: object = form_parser(self.request_dto) if self.request_multipart else ns.models[self.request_dto.__name__]
            func = ns.expect(expect)(func)
            func = ns.response(422, "Invalid request body", model=error_model)(func)

        if doc is None or doc.dto is None:
            func = ns.response(204, "No Content")(func)
        else:
            envelope_model = ns.models[register_envelope(ns, doc.dto, listing=doc.listing)]
            func = ns.response(200, "OK", model=envelope_model)(func)
            if handler_name == "post" and self._post_may_create:
                func = ns.response(201, "Created", model=envelope_model)(func)

        if doc is not None:
            for status, description in doc.extras:
                func = ns.response(status, description, model=error_model)(func)

        setattr(resource, http_verb, func)

    def _handle_all(self) -> ResponseReturnValue:
        try:
            page = int(request.args.get("page", "1"))
            limit = int(request.args.get("limit", "20"))
        except ValueError:
            return Response.failure("Invalid pagination"), 400
        page = max(1, page)
        limit = min(max(1, limit), self.max_limit)

        def dispatch() -> ResponseReturnValue:
            self._require_owner("get_all")
            return self.get_all(page, limit)

        return self._guard(dispatch)

    def _handle_get(self, raw_id: str) -> ResponseReturnValue:

        def dispatch() -> ResponseReturnValue:
            self._require_owner("get")
            return self.get(self._coerce_id(raw_id))

        return self._guard(dispatch)

    def _handle_post(self, raw_id: str) -> ResponseReturnValue:
        if self.max_content_length is not None:
            request.max_content_length = self.max_content_length

        def dispatch() -> ResponseReturnValue:
            self._require_owner("post")
            return self.post(self._coerce_id(raw_id), self._read_body())

        return self._guard(dispatch)

    def _handle_delete(self, raw_id: str) -> ResponseReturnValue:

        def dispatch() -> ResponseReturnValue:
            self._require_owner("delete")
            return self.delete(self._coerce_id(raw_id))

        return self._guard(dispatch)

    def _require_owner(self, method: str) -> None:
        if method in self.owner_only_methods and getattr(g, "wrapper_id", None) is not None:
            raise ForbiddenError("This action requires owner auth")

    def _guard(self, call: Callable[[], ResponseReturnValue]) -> ResponseReturnValue:
        try:
            return call()
        except EndpointError as exc:
            return Response.failure(str(exc)), exc.status
        except ValidationError as exc:
            details = "; ".join(
                f"{'.'.join(str(part) for part in error['loc'])}: {error['msg']}"
                for error in exc.errors()
            )
            return Response.failure(f"Invalid request body — {details}"), 422

    def _coerce_id(self, raw: str) -> int | str:
        if self.id_type is int:
            try:
                return int(raw)
            except ValueError as exc:
                raise EndpointError("Invalid id") from exc
        return raw

    def _read_body(self) -> Request | None:
        if self.request_dto is None:
            return None
        if self.request_multipart:
            return self.request_dto.model_validate(form_payload(self.request_dto))
        body = request.get_json(silent=True)
        if body is None:
            if request.get_data():
                raise EndpointError(
                    "Request body must be valid JSON (Content-Type: application/json)"
                )
            body = {}
        return self.request_dto.model_validate(body)
