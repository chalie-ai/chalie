"""Projects endpoint — the person's thread labels.

A project is a label the person files their threads under: a name and one of
the preset colours. It exists for the person alone — its name and colour reach
the thread list and never a prompt, so this controller touches no prompt
surface at all.

Routes the base contract generates from the slug ``api/routes.py`` mounts this
under:

- GET  /api/projects/all   → get_all (every project, by name)
- POST /api/projects/<id>  → post (create on the sentinel id ``-1`` only)

There is no ``get`` or ``delete``, and a project is never updated: this release
lists and creates. A POST carrying a real id therefore takes the base
contract's uniform 405, exactly as ``wrappers`` (create-only POST over rows
that do have real ids) and ``policies`` answer one.
"""

from __future__ import annotations

import sqlite3
from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.request import Request
from api.request.projects import ProjectRequest
from api.response.projects import ProjectResponse
from models.project import Project

#: A project name is a label, not a title to write essays about: past this
#: many characters the thread row it hangs on stops being scannable, so the
#: person is asked for a shorter one rather than having it cut for them.
_MAX_NAME_CHARS = 40

_UNNAMED = "Give the project a name."
_NAME_TOO_LONG = "That name is too long. Try a shorter one."
_BAD_COLOUR = "Pick one of the preset colours."
_NAME_TAKEN = "A project with that name already exists."


class Projects(Endpoint):
    """Listing and creating the person's thread labels."""

    id_type: ClassVar[type[int] | type[str]] = int
    """``projects.id`` is the SQLite autoincrement PK."""

    request_dto: ClassVar[type[Request] | None] = ProjectRequest
    response_dto = {
        "get_all": DocumentedResponse(ProjectResponse, listing=True),
        "post": DocumentedResponse(
            ProjectResponse,
            extras=(
                # 422 needs no declaration — a POST through a request_dto has
                # the structural one; these two are the statuses only this
                # handler can emit.
                (405, "POST only supports the create sentinel id (-1): a project is not updatable"),
                (409, _NAME_TAKEN),
            ),
        ),
    }

    def get_all(self, page: int = 1, limit: int = 20) -> ResponseReturnValue:
        """Every project, by name.

        The order is case-insensitive because ``projects.name`` is declared
        ``COLLATE NOCASE`` — the same collation the UNIQUE constraint collides
        names on, so the listing reads in the order the names are unique in.
        """
        items = [ProjectResponse.from_model(row) for row in Project.order_by("name").get()]
        total = len(items)
        start = (page - 1) * limit
        return ProjectResponse.listing(items[start : start + limit], page=page, limit=limit, total=total)

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        """Create one project (id ``-1``); anything else is refused.

        A project cannot be changed in this release, so a real id is not an
        update waiting to happen — it is a verb this resource does not have,
        and the base contract's 405 says so.

        Args:
            id: Must be the create sentinel ``-1``.
            data: ProjectRequest — the label's ``name`` and preset ``colour``.

        Returns:
            The created ProjectResponse, 201.
        """
        if not self.is_create(id):
            return self.not_allowed()

        dto = cast(ProjectRequest, data)
        name = (dto.name or "").strip()
        if not name:
            return ProjectResponse.failure(_UNNAMED), 422
        if len(name) > _MAX_NAME_CHARS:
            return ProjectResponse.failure(_NAME_TOO_LONG), 422
        colour = dto.colour
        if colour is None or colour not in Project.COLOURS:
            return ProjectResponse.failure(_BAD_COLOUR), 422

        try:
            project = Project(name=name, colour=colour).save()
        except sqlite3.IntegrityError:
            # The name is taken — in any case, since the UNIQUE index rides the
            # column's NOCASE collation. Ridden off the insert rather than
            # pre-queried: a lookup-then-write pair leaves a window in which
            # two creates with the same name both pass the lookup.
            return ProjectResponse.failure(_NAME_TAKEN), 409

        return ProjectResponse.from_model(project).single(), 201
