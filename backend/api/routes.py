"""routes — the single place a URL path is decided.

Every ``/api/*`` route the :class:`~api.endpoint.Endpoint` contract generates
comes from the table below. A controller never names its own path: ``Endpoint``
takes its slug and :class:`~api.action.Action` its slug and verb as constructor
arguments, so the same controller can mount under more than one path and a path
change never touches controller code.

Each entry generates the routes its base class documents:

- ``Endpoint(slug)``       → ``/api/{slug}/all``, ``/api/{slug}/<id>``
- ``Action(slug, verb)``   → ``/api/{slug}/{verb}``, ``/api/{slug}/{verb}/<id>``

Controllers hold no instance state, so one instance each is built here at import
and shared by every app :func:`~api.create_app` produces. Adding a class under
``api/endpoints/`` or ``api/actions/`` does nothing until it is listed here, so
the table is checked against those two packages at the bottom of this module: a
controller this table forgets refuses to import rather than serving a 404 nobody
traces back to a missing line.
"""

from __future__ import annotations

from importlib import import_module
from pkgutil import walk_packages

from .actions.asks.dismiss import AsksDismiss
from .actions.asks.open import AsksOpen
from .actions.asks.reply import AsksReply
from .actions.browser.history import BrowserHistory
from .actions.browser.navigate import BrowserNavigate
from .actions.browser.proceed import BrowserProceed
from .actions.browser.tabs import BrowserTabs
from .actions.capabilities.disconnect import CapabilitiesDisconnect
from .actions.capabilities.setup import CapabilitiesSetup
from .actions.capabilities.status import CapabilitiesStatus
from .actions.files.preview import FilesPreview
from .actions.lists.items import ListItems
from .actions.mcp_clients.discoverable import McpDiscoverable
from .actions.mcp_clients.test import McpTest
from .actions.mcp_clients.tools import McpTools
from .actions.memory.search import MemorySearch
from .actions.policies.blocked import BlockedAction
from .actions.policies.reset import ResetAction
from .actions.providers.api_key import ProviderApiKey
from .actions.providers.catalog import ProviderCatalog
from .actions.providers.delegate import ProviderDelegate
from .actions.providers.list_models import ProviderListModels
from .actions.providers.selected import ProviderSelected
from .actions.providers.test import ProviderTest
from .actions.providers.vision import ProviderVision
from .actions.scheduler.turns import SchedulerTurns
from .actions.settings.auto_archive import AutoArchiveAction
from .actions.settings.personality import PersonalityAction
from .actions.snapshot.export import SnapshotExportAction
from .actions.snapshot.import_ import SnapshotImportAction
from .actions.threads.archive import ThreadsArchive
from .actions.threads.batch import ThreadsBatch
from .actions.threads.edit import ThreadsEdit
from .actions.threads.project import ThreadsProject
from .actions.threads.queue import ThreadsQueue
from .actions.threads.read import ThreadsRead
from .actions.threads.rename import ThreadsRename
from .actions.threads.settings import ThreadsSettings
from .actions.voice.health import VoiceHealthAction
from .actions.voice.transcribe import VoiceTranscribeAction
from .actions.voice.transcript import VoiceTranscriptAction
from .endpoint import Endpoint
from .endpoints.agents import AgentsEndpoint
from .endpoints.capabilities import CapabilitiesEndpoint
from .endpoints.lists import Lists
from .endpoints.mcp_clients import McpClients
from .endpoints.mcp_settings import McpSettingsEndpoint
from .endpoints.policies import PoliciesEndpoint
from .endpoints.projects import Projects
from .endpoints.providers import Providers
from .endpoints.scheduler import Scheduler
from .endpoints.threads import ThreadsEndpoint
from .endpoints.tool_calls import ToolCallsEndpoint
from .endpoints.wrappers import WrappersEndpoint

ROUTES: tuple[Endpoint, ...] = (
    AgentsEndpoint("agents"),

    AsksDismiss("asks", "dismiss"),
    AsksOpen("asks", "open"),
    AsksReply("asks", "reply"),

    BrowserHistory("browser", "history"),
    BrowserNavigate("browser", "navigate"),
    BrowserProceed("browser", "proceed"),
    BrowserTabs("browser", "tabs"),

    CapabilitiesEndpoint("capabilities"),
    CapabilitiesDisconnect("capabilities", "disconnect"),
    CapabilitiesSetup("capabilities", "setup"),
    CapabilitiesStatus("capabilities", "status"),

    FilesPreview("files", "preview"),

    Lists("lists"),
    ListItems("lists", "items"),

    McpClients("mcp-clients"),
    McpDiscoverable("mcp-clients", "discoverable"),
    McpTest("mcp-clients", "test"),
    McpTools("mcp-clients", "tools"),

    McpSettingsEndpoint("mcp-server"),

    MemorySearch("memory", "search"),

    PoliciesEndpoint("policies"),
    BlockedAction("policies", "blocked"),
    ResetAction("policies", "reset"),

    Projects("projects"),

    Providers("providers"),
    ProviderApiKey("providers", "api-key"),
    ProviderCatalog("providers", "catalog"),
    ProviderDelegate("providers", "delegate"),
    ProviderListModels("providers", "list-models"),
    ProviderSelected("providers", "selected"),
    ProviderTest("providers", "test"),
    ProviderVision("providers", "vision"),

    Scheduler("scheduler"),
    SchedulerTurns("scheduler", "turns"),

    AutoArchiveAction("settings", "auto-archive"),
    PersonalityAction("settings", "personality"),

    SnapshotExportAction("snapshot", "export"),
    SnapshotImportAction("snapshot", "import"),

    ThreadsEndpoint("threads"),
    ThreadsArchive("threads", "archive"),
    ThreadsRename("threads", "rename"),
    ThreadsProject("threads", "project"),
    ThreadsRead("threads", "read"),
    ThreadsBatch("threads", "batch"),
    ThreadsSettings("threads", "settings"),
    ThreadsQueue("threads", "queue"),
    ThreadsEdit("threads", "edit"),

    ToolCallsEndpoint("tool-calls"),

    VoiceHealthAction("voice", "health"),
    VoiceTranscribeAction("voice", "transcribe"),
    VoiceTranscriptAction("voice", "transcript"),

    WrappersEndpoint("wrappers"),
)
"""Every mounted controller, grouped by slug. Order is presentational only —
Flask matches on the generated rule, never on registration order."""


def _verify_every_controller_is_mounted() -> None:
    """Refuse to import while a declared controller has no URL.

    Walks every module under ``api/endpoints`` and ``api/actions`` and diffs the
    controller classes it finds against the table above. Classes are matched on
    ``__module__``, so one a package ``__init__`` re-exports is judged once —
    where it is defined — and the shared ``Endpoint``/``Action`` bases, which
    live outside both packages, are never candidates.

    Raising here rather than reporting it from a test is deliberate: the failure
    mode this catches is a 404 in production that reads like a frontend bug, and
    no amount of green test output makes an unreachable controller reachable.
    """
    mounted = {type(controller) for controller in ROUTES}
    unmounted: set[type[Endpoint]] = set()
    for subpackage_name in ("endpoints", "actions"):
        subpackage = import_module(f"{__package__}.{subpackage_name}")
        for module_info in walk_packages(subpackage.__path__, prefix=f"{subpackage.__name__}."):
            module = import_module(module_info.name)
            for attribute in vars(module).values():
                if (
                    isinstance(attribute, type)
                    and issubclass(attribute, Endpoint)
                    and attribute.__module__ == module_info.name
                    and attribute not in mounted
                ):
                    unmounted.add(attribute)

    if unmounted:
        names = ", ".join(sorted(f"{c.__module__}.{c.__name__}" for c in unmounted))
        raise RuntimeError(
            f"declared but absent from ROUTES in api/routes.py, so unreachable: {names}. "
            "Add an Endpoint(slug) or Action(slug, verb) entry for each, or delete the class."
        )


_verify_every_controller_is_mounted()
