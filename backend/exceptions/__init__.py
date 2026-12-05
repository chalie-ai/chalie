"""Single import surface for every Chalie custom exception.

Import from the package directly::

    from exceptions import ChalieException, NotFoundError, RateLimitError

Every name lives canonically in :mod:`exceptions.exception`; this module
only re-exports so callers never depend on the internal file layout.
"""

from exceptions.chalie_exception import ChalieException
from exceptions.exception import (
    AgentStopped,
    AskReplyInvalid,
    ConflictError,
    DownloadTooLarge,
    EmptyCompletionLoop,
    EndpointError,
    ForbiddenError,
    McpServerUnreachable,
    McpToolUnknown,
    NewsFetchError,
    NoReadableContent,
    NoTextContent,
    NotAFile,
    NotFoundError,
    ProviderError,
    ProviderResponseError,
    ProviderRetriesExhaustedError,
    RateLimitError,
    RateLimitException,
    ContextLimit,
    RunAwayLoop,
    SnapshotError,
    StepCapExceeded,
    SourceIsImage,
    SystemPathBlocked,
    TelegramApiError,
    ThreadArchived,
    TurnCompactionFailed,
    UnifiCallFailed,
    UnroutedPromptChannel,
    VaultLockedError,
)

__all__ = [
    "AgentStopped",
    "AskReplyInvalid",
    "ChalieException",
    "ConflictError",
    "DownloadTooLarge",
    "EmptyCompletionLoop",
    "EndpointError",
    "ForbiddenError",
    "McpServerUnreachable",
    "McpToolUnknown",
    "NewsFetchError",
    "NoReadableContent",
    "NoTextContent",
    "NotAFile",
    "NotFoundError",
    "ProviderError",
    "ProviderResponseError",
    "ProviderRetriesExhaustedError",
    "RateLimitError",
    "RateLimitException",
    "ContextLimit",
    "RunAwayLoop",
    "SnapshotError",
    "StepCapExceeded",
    "SourceIsImage",
    "SystemPathBlocked",
    "TelegramApiError",
    "ThreadArchived",
    "TurnCompactionFailed",
    "UnifiCallFailed",
    "UnroutedPromptChannel",
    "VaultLockedError",
]
