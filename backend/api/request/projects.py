"""Request DTO for the projects endpoint group.

Only the create route consumes a JSON body: a project's ``name`` and its
``colour`` preset key. Both fields are optional here, unlike a rename's DTO,
because every refusal this route makes — a blank name, a name past the
ceiling, an unknown colour — is a semantic judgement the endpoint answers with
its own copy (422 through the failure envelope), not a shape error the
boundary invents wording for. The DTO holds the shape; the handler holds the
rules.
"""

from __future__ import annotations

from .request import Request


class ProjectRequest(Request):
    """Inbound body for a project create — the label's name and colour key."""

    name: str | None = None
    colour: str | None = None
