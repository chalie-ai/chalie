from __future__ import annotations

import logging
from typing import TYPE_CHECKING, ClassVar

from exceptions.chalie_exception import ChalieException

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)


class EndpointError(ChalieException):
    """Typed endpoint failure; the base maps it onto the error envelope with its status."""

    status: ClassVar[int] = 400


class NotFoundError(EndpointError):
    """Requested resource does not exist."""

    status: ClassVar[int] = 404


class ForbiddenError(EndpointError):
    """Authenticated, but not permitted to perform this action."""

    status: ClassVar[int] = 403


class ConflictError(EndpointError):
    """Raised when a request conflicts with the current state of the resource."""

    status: ClassVar[int] = 409


class ProviderError(ChalieException):
    """Base for all provider communication errors."""

    def rejected(self, *, new_file: bool) -> bool:
        return False


class ContextLimit(ProviderError):

    def __init__(self, message: str, mp: MessageProcessor | None = None, *,
                 window: int = 0, measured: int = 0,
                 provider: str = "", model: str = "") -> None:
        super().__init__(message)
        self.mp = mp
        self.window = window
        self.measured = measured
        self.provider = provider
        self.model = model

    def rejected(self, *, new_file: bool) -> bool:
        return True


class ReplyCutOff(ContextLimit):
    """The provider took the request but cut its reply off for length."""

    def rejected(self, *, new_file: bool) -> bool:
        return False


_REJECTED_STATUSES = frozenset({413, 415})
_REJECTED_WITH_NEW_FILE = _REJECTED_STATUSES | {400, 422}


class ProviderResponseError(ProviderError):

    def __init__(self, message: str, response_code: int = 0, provider: str = "",
                 *, retry_after_s: float | None = None) -> None:
        super().__init__(message)
        self.response_code = response_code
        self.provider = provider
        self.retry_after_s = retry_after_s

    def rejected(self, *, new_file: bool) -> bool:
        return self.response_code in (_REJECTED_WITH_NEW_FILE if new_file else _REJECTED_STATUSES)


class ProviderTimeoutError(ProviderResponseError):
    """A provider call attempt passed its wall-clock deadline; raised to the caller after the last attempt."""


class RateLimitError(ProviderResponseError):
    """HTTP 429 from a provider; may carry the wait the provider asked for."""

    def __init__(self, message: str, provider: str = "",
                 *, retry_after_s: float | None = None) -> None:
        super().__init__(message, response_code=429, provider=provider, retry_after_s=retry_after_s)


class VideoNotAccepted(ProviderResponseError):

    def __init__(self) -> None:
        super().__init__("This provider does not accept videos.", response_code=415)


class StepCapExceeded(ChalieException):
    """A turn took more model steps than its config's ``max_steps`` allows;
    ``_drive`` stamps the turn CRASHED."""


class RunAwayLoop(ChalieException):
    pass


class EmptyCompletionLoop(ChalieException):
    pass


class CompactionFailed(ChalieException):
    pass


class ThreadArchived(ConflictError):

    def __init__(self, channel: str, turn_id: int) -> None:
        super().__init__("This thread is archived. Restore it to continue.")
        self.channel = channel
        self.turn_id = turn_id


class ThreadQueued(ChalieException):
    pass


class ProjectRefused(ChalieException):

    def __init__(self, message: str, status: int) -> None:
        super().__init__(message)
        self.status = status


class UnroutedPromptChannel(ChalieException):

    def __init__(self, channel: str) -> None:
        super().__init__(
            f"Channel {channel!r} has no prompt builder in PromptService.user_prompt — "
            f"a config was added without its dispatch arm"
        )
        self.channel = channel


class SearchEngineError(ChalieException):
    """One engine call that failed; the message names the engine and what happened."""


class McpToolUnknown(ChalieException):
    pass


class McpServerUnreachable(ChalieException):

    def __init__(self, server_name: str, detail: str) -> None:
        super().__init__(f"MCP server {server_name!r} is unreachable: {detail}")
        self.server_name = server_name
        self.detail: str = detail


class DownloadTooLarge(ChalieException):
    """Raised by :func:`stream_to_file` when a download exceeds its byte cap.
    The partial file is removed before this is raised — never a silent truncation."""

    def __init__(self, max_bytes: int) -> None:
        super().__init__(f"download exceeds the {max_bytes}-byte cap")
        self.max_bytes = max_bytes


class TelegramApiError(ChalieException):
    pass


class UnifiCallFailed(ChalieException):
    pass


class AskReplyInvalid(ChalieException):
    """A reply whose value is wrong for its ask's kind; the ask stays open.
    The message names the kind only, never the value."""


class VaultLockedError(ChalieException):
    pass


class SnapshotError(ChalieException):
    """Raised when an import is rejected loudly (bad password handled by the
    zip layer, corrupt zip, checksum mismatch, or a schema-downgrade block)."""


class SystemPathBlocked(ChalieException):
    """Reading a system path (/etc, /proc, /dev, /sys, /var/run) was refused.
    The ``read`` ability maps this to ``code=system-path-blocked``."""


class NotAFile(ChalieException):
    """The path exists but is not a regular file.
    The ``read`` ability maps this to ``code=not-a-file``."""


class SourceIsImage(ChalieException):
    """The source is an image; ``read`` is a text reader.
    The ``read`` ability maps this to ``code=not-text``."""


class SourceIsPdf(ChalieException):
    """The source is a PDF; ``read`` is a text reader.
    The ``read`` ability maps this to ``code=not-text``."""


class SourceIsVideo(ChalieException):
    """The source is a video; ``read`` is a text reader.
    The ``read`` ability maps this to ``code=not-text``."""


class NoTextContent(ChalieException):
    """A file was read but yielded no text.
    The ``read`` ability maps this to ``code=no-text-content``."""


class NotText(ChalieException):
    """The file's bytes are not text; ``read`` refuses it with ``code=not-text``."""


class NoReadableContent(ChalieException):
    """A URL was fetched but yielded no readable text.
    The ``read`` ability maps this to ``code=no-readable-content``."""


class NothingEncoded(ChalieException):
    """An ffmpeg run finished without writing a single video frame."""
