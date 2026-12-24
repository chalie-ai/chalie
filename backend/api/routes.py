from __future__ import annotations

from importlib import import_module
from pkgutil import walk_packages

from .actions.accounts.avatar import AccountsAvatarAction
from .actions.accounts.deactivate import AccountsDeactivate
from .actions.accounts.password import AccountsPassword
from .actions.accounts.providers import AccountsProviders
from .actions.accounts.reactivate import AccountsReactivate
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
from .actions.policies.blocked import BlockedAction
from .actions.policies.reset import ResetAction
from .actions.profile.avatar import ProfileAvatarAction
from .actions.profile.details import ProfileDetailsAction
from .actions.profile.password import ProfilePasswordAction
from .actions.providers.api_key import ProviderApiKey
from .actions.providers.available import ProviderAvailableAction
from .actions.providers.catalog import ProviderCatalog
from .actions.providers.delegate import ProviderDelegate
from .actions.providers.list_models import ProviderListModels
from .actions.providers.selected import ProviderSelected
from .actions.providers.video import ProviderVideo
from .actions.providers.vision import ProviderVision
from .actions.scheduler.turns import SchedulerTurns
from .actions.settings.auto_archive import AutoArchiveAction
from .actions.settings.personality import PersonalityAction
from .actions.snapshot.export import SnapshotExportAction
from .actions.snapshot.import_ import SnapshotImportAction
from .actions.threads.archive import ThreadsArchive
from .actions.threads.batch import ThreadsBatch
from .actions.threads.delete import ThreadsDelete
from .actions.threads.edit import ThreadsEdit
from .actions.threads.fork import ThreadsFork
from .actions.threads.project import ThreadsProject
from .actions.threads.queue import ThreadsQueue
from .actions.threads.read import ThreadsRead
from .actions.threads.rename import ThreadsRename
from .actions.threads.settings import ThreadsSettings
from .actions.tool_calls.image import ToolCallsImage
from .actions.voice.health import VoiceHealthAction
from .actions.voice.transcribe import VoiceTranscribeAction
from .actions.voice.transcript import VoiceTranscriptAction
from .endpoint import Endpoint
from .endpoints.accounts import Accounts
from .endpoints.agents import AgentsEndpoint
from .endpoints.artifacts import Artifacts
from .endpoints.avatars import Avatars
from .endpoints.capabilities import CapabilitiesEndpoint
from .endpoints.lists import Lists
from .endpoints.mcp_clients import McpClients
from .endpoints.mcp_settings import McpSettingsEndpoint
from .endpoints.policies import PoliciesEndpoint
from .endpoints.projects import Projects
from .endpoints.providers import Providers
from .endpoints.scheduler import Scheduler
from .endpoints.skills import SkillsEndpoint
from .endpoints.threads import ThreadsEndpoint
from .endpoints.thinking import ThinkingEndpoint
from .endpoints.tool_calls import ToolCallsEndpoint
from .endpoints.turns import TurnsEndpoint
from .endpoints.wrappers import WrappersEndpoint

ROUTES: tuple[Endpoint, ...] = (
    Accounts("accounts"),
    AccountsAvatarAction("accounts", "avatar"),
    AccountsDeactivate("accounts", "deactivate"),
    AccountsPassword("accounts", "password"),
    AccountsProviders("accounts", "providers"),
    AccountsReactivate("accounts", "reactivate"),

    AgentsEndpoint("agents"),

    Artifacts("artifacts"),

    Avatars("avatars"),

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

    PoliciesEndpoint("policies"),
    BlockedAction("policies", "blocked"),
    ResetAction("policies", "reset"),

    ProfileAvatarAction("profile", "avatar"),
    ProfileDetailsAction("profile", "details"),
    ProfilePasswordAction("profile", "password"),

    Projects("projects"),

    Providers("providers"),
    ProviderApiKey("providers", "api-key"),
    ProviderAvailableAction("providers", "available"),
    ProviderCatalog("providers", "catalog"),
    ProviderDelegate("providers", "delegate"),
    ProviderListModels("providers", "list-models"),
    ProviderSelected("providers", "selected"),
    ProviderVideo("providers", "video"),
    ProviderVision("providers", "vision"),

    Scheduler("scheduler"),
    SchedulerTurns("scheduler", "turns"),

    SkillsEndpoint("skills"),

    AutoArchiveAction("settings", "auto-archive"),
    PersonalityAction("settings", "personality"),

    SnapshotExportAction("snapshot", "export"),
    SnapshotImportAction("snapshot", "import"),

    ThinkingEndpoint("thinking"),

    ThreadsEndpoint("threads"),
    ThreadsArchive("threads", "archive"),
    ThreadsRename("threads", "rename"),
    ThreadsProject("threads", "project"),
    ThreadsDelete("threads", "delete"),
    ThreadsFork("threads", "fork"),
    ThreadsRead("threads", "read"),
    ThreadsBatch("threads", "batch"),
    ThreadsSettings("threads", "settings"),
    ThreadsQueue("threads", "queue"),
    ThreadsEdit("threads", "edit"),

    ToolCallsEndpoint("tool-calls"),
    ToolCallsImage("tool-calls", "image"),

    TurnsEndpoint("turns"),

    VoiceHealthAction("voice", "health"),
    VoiceTranscribeAction("voice", "transcribe"),
    VoiceTranscriptAction("voice", "transcript"),

    WrappersEndpoint("wrappers"),
)


def _verify_every_controller_is_mounted() -> None:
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
