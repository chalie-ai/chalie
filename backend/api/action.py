from __future__ import annotations

import re
from typing import ClassVar

from flask.typing import ResponseReturnValue
from flask_restx import Namespace, Resource

from .auth import require_auth, require_auth_url_token, require_master
from .endpoint import Endpoint

_VERB_PATTERN = re.compile(r"[a-z0-9]+(?:-[a-z0-9]+)*")


class Action(Endpoint):
    """Base for every verb endpoint; subclasses hold controller logic only."""

    _post_may_create: ClassVar[bool] = False

    id_converter: ClassVar[str] = "string"

    def __init__(self, slug: str, verb: str) -> None:
        super().__init__(slug)
        if verb == "all":
            raise ValueError(f'Action verb "all" is reserved — it collides with /api/{slug}/all')
        if not _VERB_PATTERN.fullmatch(verb):
            raise ValueError(
                f'Action verb "{verb}" must be kebab-case ([a-z0-9-], no leading/trailing dash)'
            )
        self.verb = verb

    def namespace(self) -> Namespace:
        ns = Namespace(
            self.slug,
            path=f"/api/{self.slug}",
            description=f"{self.slug} {self.verb} action",
        )
        action = self
        if self.master_only:
            auth = require_master
        elif self.url_token_auth:
            auth = require_auth_url_token
        else:
            auth = require_auth

        class VerbResource(Resource):
            """Generated id-less routes — dispatched with the ``-1`` sentinel."""

            @auth
            def get(self) -> ResponseReturnValue:
                return action._handle_get("-1")

            @auth
            def post(self) -> ResponseReturnValue:
                return action._handle_post("-1")

            @auth
            def put(self) -> ResponseReturnValue:
                return action.not_allowed()

            @auth
            def delete(self) -> ResponseReturnValue:
                return action._handle_delete("-1")

        class VerbItemResource(Resource):
            """Generated id-addressed routes: GET/POST/DELETE /api/{slug}/{verb}/<id>."""

            @auth
            def get(self, id: str) -> ResponseReturnValue:
                return action._handle_get(id)

            @auth
            def post(self, id: str) -> ResponseReturnValue:
                return action._handle_post(id)

            @auth
            def put(self, id: str) -> ResponseReturnValue:
                return action.not_allowed()

            @auth
            def delete(self, id: str) -> ResponseReturnValue:
                return action._handle_delete(id)

        ns.route(f"/{self.verb}", endpoint=f"{self.slug}__{self.verb}")(VerbResource)
        ns.route(f"/{self.verb}/<{self.id_converter}:id>", endpoint=f"{self.slug}__{self.verb}__item")(VerbItemResource)
        verb_map: dict[str, str | None] = {"get": "get", "post": "post", "put": None, "delete": "delete"}
        self._document(ns, [(VerbResource, verb_map), (VerbItemResource, verb_map)])
        return ns
