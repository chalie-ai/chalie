from pathlib import Path

_PENDING_RESTORE_DIR = ".pending-restore"
_SNAPSHOT_STAGING_DIR = ".snapshot-staging"


class FileMapperService:
    """Resolves all file-system paths used by Chalie."""

    _LEGACY_DB_NAME: str = "chalie.db"
    _LEGACY_TELEMETRY_NAME: str = "telemetry.json"
    _VERSIONED_DB_PREFIX: str = "chalie-"
    _VERSIONED_DB_SUFFIX: str = ".sqlite"

    _CHALIE_ROOT: Path = Path(__file__).resolve().parents[2]
    _BACKEND_DIR: Path = _CHALIE_ROOT / "backend"
    _FRONTEND_DIR: Path = _CHALIE_ROOT / "frontend"
    _DATA_DIR: Path = _CHALIE_ROOT / "data"
    _SECURE_DIR: Path = _DATA_DIR / "secure"
    _RESOURCES_DIR: Path = _CHALIE_ROOT / "resources"
    _ABILITIES_DIR: Path = _BACKEND_DIR / "abilities"
    _CONFIGS_DIR: Path = _BACKEND_DIR / "configs"
    _PRETRAINED_DIR: Path = _BACKEND_DIR / "pre-trained"
    _CAPABILITIES_DIR: Path = _BACKEND_DIR / "capabilities"
    _MODELS_DIR: Path = _DATA_DIR / "models"
    _DOCUMENTS_DIR: Path = _DATA_DIR / "documents"
    _VOICE_MODELS_DIR: Path = _RESOURCES_DIR / "voice-models"
    _BROWSER_DIR: Path = _RESOURCES_DIR / "browser"
    _VOICE_DIR: Path = _DATA_DIR / "generated" / "voice"
    _CODE_AGENT_WORKSPACE_DIR: Path = _DATA_DIR / "code_agent_workspace"

    @classmethod
    def get_db_path(cls) -> Path:
        from services.app_version import get_version
        return cls.get_versioned_db_path(get_version())

    @classmethod
    def get_legacy_db_path(cls) -> Path:
        return cls._DATA_DIR / cls._LEGACY_DB_NAME

    @classmethod
    def get_versioned_db_path(cls, version: str) -> Path:
        return cls._DATA_DIR / f"{cls._VERSIONED_DB_PREFIX}{version}{cls._VERSIONED_DB_SUFFIX}"

    @classmethod
    def version_from_db_path(cls, path: str | Path) -> str | None:
        name = Path(path).name
        if not (
            name.startswith(cls._VERSIONED_DB_PREFIX)
            and name.endswith(cls._VERSIONED_DB_SUFFIX)
        ):
            return None
        version = name[len(cls._VERSIONED_DB_PREFIX):-len(cls._VERSIONED_DB_SUFFIX)]
        return version if version else None

    @classmethod
    def get_telemetry_json_path(cls, user_id: int) -> Path:
        return cls._DATA_DIR / "telemetry" / f"{user_id}.json"

    @classmethod
    def get_legacy_telemetry_json_path(cls) -> Path:
        return cls._DATA_DIR / cls._LEGACY_TELEMETRY_NAME

    @classmethod
    def get_secure_dir(cls) -> Path:
        return cls._SECURE_DIR

    @classmethod
    def get_vault_key_path(cls) -> Path:
        return cls._DATA_DIR / "vault.key"

    @classmethod
    def get_vault_backup_path(cls, user_id: int, stamp: str) -> Path:
        return cls._SECURE_DIR / f"vault_backup_u{user_id}_{stamp}.json"

    @classmethod
    def list_vault_backups(cls, user_id: int | None = None) -> list[Path]:
        if not cls._SECURE_DIR.is_dir():
            return []
        if user_id is None:
            return sorted(cls._SECURE_DIR.glob("vault_backup_*.json"), reverse=True)
        own = cls._SECURE_DIR.glob(f"vault_backup_u{user_id}_*.json")
        legacy = [
            path for path in cls._SECURE_DIR.glob("vault_backup_*.json")
            if user_id == 1 and not path.name.startswith("vault_backup_u")
        ]
        return sorted([*own, *legacy], reverse=True)

    @classmethod
    def get_ssl_cert_path(cls) -> Path:
        return cls._SECURE_DIR / "ssl_cert.pem"

    @classmethod
    def get_ssl_key_path(cls) -> Path:
        return cls._SECURE_DIR / "ssl_key.pem"

    @classmethod
    def get_schema_path(cls) -> Path:
        return cls._BACKEND_DIR / "schema.sql"

    @classmethod
    def get_version_path(cls) -> Path:
        return cls._CHALIE_ROOT / "VERSION"

    @classmethod
    def get_policy_defaults_path(cls) -> Path:
        return cls._ABILITIES_DIR / "assets" / "policy_defaults.json"

    @classmethod
    def get_artifact_template_path(cls) -> Path:
        return cls._ABILITIES_DIR / "assets" / "artifact_template.html"

    @classmethod
    def get_mcp_tools_db_path(cls) -> Path:
        return cls._DATA_DIR / "mcp_tools.sqlite"

    @classmethod
    def get_file_index_db_path(cls) -> Path:
        return cls._DATA_DIR / "file_index.sqlite"

    @classmethod
    def get_search_providers_db_path(cls) -> Path:
        return cls._BACKEND_DIR / "tools" / "search" / "assets" / "search_tool_providers.sqlite"

    @classmethod
    def get_abilities_sha_path(cls) -> Path:
        return cls._PRETRAINED_DIR / "abilities_sha.json"

    @classmethod
    def get_chalie_root(cls, *parts: str) -> Path:
        return cls._CHALIE_ROOT.joinpath(*parts) if parts else cls._CHALIE_ROOT

    @classmethod
    def get_backend_path(cls, *parts: str) -> Path:
        return cls._BACKEND_DIR.joinpath(*parts) if parts else cls._BACKEND_DIR

    @classmethod
    def get_frontend_path(cls, *parts: str) -> Path:
        return cls._FRONTEND_DIR.joinpath(*parts) if parts else cls._FRONTEND_DIR

    @classmethod
    def get_data_path(cls, *parts: str) -> Path:
        return cls._DATA_DIR.joinpath(*parts) if parts else cls._DATA_DIR

    @classmethod
    def get_pending_restore_path(cls, *parts: str) -> Path:
        return cls.get_data_path(_PENDING_RESTORE_DIR, *parts)

    @classmethod
    def get_snapshot_staging_path(cls, *parts: str) -> Path:
        return cls.get_data_path(_SNAPSHOT_STAGING_DIR, *parts)

    @classmethod
    def get_resources_path(cls, *parts: str) -> Path:
        return cls._RESOURCES_DIR.joinpath(*parts) if parts else cls._RESOURCES_DIR

    @classmethod
    def get_abilities_path(cls, *parts: str) -> Path:
        return cls._ABILITIES_DIR.joinpath(*parts) if parts else cls._ABILITIES_DIR

    @classmethod
    def get_configs_path(cls, *parts: str) -> Path:
        return cls._CONFIGS_DIR.joinpath(*parts) if parts else cls._CONFIGS_DIR

    @classmethod
    def get_pretrained_path(cls, *parts: str) -> Path:
        return cls._PRETRAINED_DIR.joinpath(*parts) if parts else cls._PRETRAINED_DIR

    @classmethod
    def get_models_path(cls, *parts: str) -> Path:
        return cls._MODELS_DIR.joinpath(*parts) if parts else cls._MODELS_DIR

    @classmethod
    def get_documents_path(cls, *parts: str) -> Path:
        return cls._DOCUMENTS_DIR.joinpath(*parts) if parts else cls._DOCUMENTS_DIR

    @classmethod
    def get_voice_models_path(cls, *parts: str) -> Path:
        return cls._VOICE_MODELS_DIR.joinpath(*parts) if parts else cls._VOICE_MODELS_DIR

    @classmethod
    def get_browser_executable_path(cls) -> Path:
        return cls._BROWSER_DIR / "chrome-headless-shell"

    @classmethod
    def get_browser_profile_path(cls) -> Path:
        return cls._DATA_DIR / "browser" / "profile"

    @classmethod
    def get_browser_app_path(cls) -> Path:
        return cls._DATA_DIR / "browser" / "Chalie Browser.app"

    @classmethod
    def get_voice_path(cls, *parts: str) -> Path:
        return cls._VOICE_DIR.joinpath(*parts) if parts else cls._VOICE_DIR

    @classmethod
    def get_capabilities_path(cls, *parts: str) -> Path:
        return cls._CAPABILITIES_DIR.joinpath(*parts) if parts else cls._CAPABILITIES_DIR

    @classmethod
    def get_code_agent_workspace_path(cls, *parts: str) -> Path:
        return cls._CODE_AGENT_WORKSPACE_DIR.joinpath(*parts) if parts else cls._CODE_AGENT_WORKSPACE_DIR

    @classmethod
    def get_web_pages_path(cls, *parts: str) -> Path:
        base = cls._DATA_DIR / "web" / "pages"
        return base.joinpath(*parts) if parts else base

    @classmethod
    def get_downloads_path(cls, *parts: str) -> Path:
        base = cls._DATA_DIR / "downloads"
        return base.joinpath(*parts) if parts else base

    @classmethod
    def get_artifacts_path(cls, *parts: str) -> Path:
        base = cls._DATA_DIR / "artifacts"
        return base.joinpath(*parts) if parts else base

    @classmethod
    def get_avatar_dir(cls, user_id: int) -> Path:
        return cls._DATA_DIR / "avatars" / str(user_id)

    @classmethod
    def get_avatar_path(cls, user_id: int, token: str) -> Path:
        return cls.get_avatar_dir(user_id) / f"{token}.png"

    @classmethod
    def get_attachments_path(cls) -> Path:
        return cls._DATA_DIR / "attachments"

    @classmethod
    def get_thread_attachment_dir(cls, thread_id: int) -> Path:
        return cls.get_attachments_path() / str(thread_id)

    @classmethod
    def validate_document_path(cls, full_path: str) -> bool:
        import os
        real = os.path.realpath(full_path)
        root = os.path.realpath(str(cls._DOCUMENTS_DIR))
        return real.startswith(root + os.sep) or real == root
