import math
import re
import shutil
import sqlite3
import zlib
from collections.abc import Iterator
from pathlib import Path
from typing import TYPE_CHECKING
from unittest.mock import patch

import pytest

pytest_plugins = ("tests._browser_live",)

if TYPE_CHECKING:
    from services.memory_store import MemoryStore


@pytest.fixture(scope='session')
def _db_template(tmp_path_factory: pytest.TempPathFactory) -> str:
    import run as _run
    import services.database as _newdb
    from services.file_mapper_service import FileMapperService
    from services.policy_manager import PolicyManager
    from services.versioned_database_service import VersionedDatabaseService

    template_dir = tmp_path_factory.mktemp('db_template')
    template_path = str(template_dir / 'template.db')

    with patch.object(FileMapperService, 'get_db_path', return_value=Path(template_path)):
        _newdb.Database.close()
        VersionedDatabaseService().provision()
        _run._backfill_redesign_columns()

        PolicyManager().apply_seed()

        _newdb.Database.conn().execute("PRAGMA wal_checkpoint(TRUNCATE)")
        _newdb.Database.close()
    return template_path


@pytest.fixture
def db(_db_template: str, tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Iterator[sqlite3.Connection]:
    import services.database as _newdb
    from services.file_mapper_service import FileMapperService

    test_db_path = str(tmp_path / 'test.db')
    shutil.copy2(_db_template, test_db_path)

    monkeypatch.setattr(FileMapperService, 'get_db_path', lambda *_: Path(test_db_path))
    monkeypatch.setattr(FileMapperService, 'get_telemetry_json_path', lambda *_: tmp_path / 'telemetry.json')
    _newdb.Database.close()
    _newdb.Database().bind()

    from services.telemetry_service import TelemetryService
    TelemetryService._cache = None
    from services.mcp_client_service import McpClientService
    McpClientService._connected = {}
    from services.provider_cache_service import ProviderCacheService
    ProviderCacheService._providers = {}
    ProviderCacheService._version = None

    conn = _newdb.Database.conn()
    try:
        yield conn
    finally:
        _newdb.Database.close()
        TelemetryService._cache = None
        McpClientService._connected = {}
        ProviderCacheService._providers = {}
        ProviderCacheService._version = None


SEEDED_CONTEXT_WINDOW = 120_000


@pytest.fixture
def chat_provider(db: sqlite3.Connection) -> sqlite3.Connection:
    db.execute(
        "INSERT INTO providers (name, platform, model, host, context_window) "
        "VALUES ('test-chat-provider', 'ollama', 'test-model', "
        "'http://localhost:11434', ?)",
        (SEEDED_CONTEXT_WINDOW,),
    )
    row = db.execute(
        "SELECT id FROM providers WHERE name = 'test-chat-provider'"
    ).fetchone()
    db.execute(
        "INSERT INTO settings (key, value, value_type, description) "
        "VALUES ('selected_provider_id', ?, 'int', 'seeded by the chat_provider fixture') "
        "ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        (str(row["id"]),),
    )
    db.commit()
    return db


@pytest.fixture
def models(chat_provider: sqlite3.Connection) -> tuple[int, int]:
    chat_provider.execute(
        "INSERT INTO providers (name, platform, model, host, context_window) "
        "VALUES ('second-provider', 'ollama', 'second-model', 'http://localhost:11434', ?)",
        (SEEDED_CONTEXT_WINDOW,),
    )
    chat_provider.commit()
    ids = {
        str(row["name"]): int(row["id"])
        for row in chat_provider.execute("SELECT id, name FROM providers").fetchall()
    }
    return ids["test-chat-provider"], ids["second-provider"]


@pytest.fixture
def earlier_agents(db: sqlite3.Connection) -> None:
    from abilities.web_search import WebSearchAbility
    from configs.enums.channels import Channel
    from models.agent import Agent
    from services.database import Database
    from tests._delegates import EARLIER_AGENTS

    with Database.transaction():
        for n in range(1, EARLIER_AGENTS + 1):
            agent = Agent(
                type=WebSearchAbility.NAME, prompt="an earlier search",
                spawned_by_channel=Channel.SCHEDULE.value, spawned_in_turn=n, turn_id=100_000 + n,
                context_id=None,
            ).insert()
            Agent.end(agent.agent_id, agent.turn_id, Agent.DONE, None)


@pytest.fixture(autouse=True)
def _isolate_vault_backups(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    from services.file_mapper_service import FileMapperService
    monkeypatch.setattr(FileMapperService, "_SECURE_DIR", tmp_path / "secure")


@pytest.fixture(autouse=True)
def _logged_in() -> Iterator[None]:
    import os

    from services.vault_service import _vault_state
    _vault_state.dek = os.urandom(32)
    yield
    _vault_state.dek = None


@pytest.fixture(scope="session", autouse=True)
def _instant_provider_resends() -> Iterator[None]:
    patch_ = pytest.MonkeyPatch()
    patch_.setattr("controllers.message_processor._PROVIDER_RETRY_WAITS_S", (0.0, 0.0))
    yield
    patch_.undo()


@pytest.fixture(scope="session", autouse=True)
def _quiesce_user_synthesis() -> "Iterator[None]":
    from services.user_synthesis_generator import UserSynthesisGenerator
    patch_ = pytest.MonkeyPatch()
    patch_.setattr(
        UserSynthesisGenerator, "on_compaction", lambda self, channel, folded_block: None
    )
    yield
    patch_.undo()


@pytest.fixture(scope="session", autouse=True)
def _quiesce_voice_presynthesis() -> "Iterator[None]":
    from controllers.message_processor import MessageProcessor
    patch_ = pytest.MonkeyPatch()
    patch_.setattr(MessageProcessor, "_voice_presynthesis", lambda self: None)
    yield
    patch_.undo()


@pytest.fixture
def store() -> "Iterator[MemoryStore]":
    from services.memory_store import MemoryStore
    _store = MemoryStore()
    with patch('services.memory_store.get_shared_store', return_value=_store), \
         patch('services.memory_client.MemoryClientService.create_connection', return_value=_store):
        yield _store


@pytest.fixture
def authed_client(db: sqlite3.Connection) -> Iterator[tuple[object, sqlite3.Connection, object]]:
    from api import create_app
    from services.memory_store import MemoryStore

    real_store = MemoryStore()

    with patch('services.auth_session_service.validate_session', return_value=True), \
         patch('services.memory_store.get_shared_store', return_value=real_store), \
         patch('services.memory_client.MemoryClientService.create_connection', return_value=real_store):
        app = create_app()
        app.config['TESTING'] = True
        with app.test_client() as client:
            yield (client, db, real_store)


class _FixedEmbedder:
    """Deterministic stand-in for the embedding model: every text maps to the
    same 768-d unit vector, matching the vec-table dimension."""

    def generate_embedding(self, text: str, mp: object = None) -> list[float]:
        return [1.0] + [0.0] * 767


@pytest.fixture
def fixed_embedder(monkeypatch: pytest.MonkeyPatch) -> None:
    emb = _FixedEmbedder()
    monkeypatch.setattr("services.embedding_service.get_embedding_service", lambda: emb)
    monkeypatch.setattr("services.memory_recall_service.get_embedding_service", lambda: emb)


class _LexicalEmbedder:
    """Deterministic stand-in whose vectors move with the words in the text: each
    token claims a dimension, so vec0 distance falls as word overlap rises."""

    def generate_embedding(self, text: str, mp: object = None) -> list[float]:
        vec = [0.0] * 768
        for token in re.findall(r"[a-z0-9]+", text.lower()):
            vec[zlib.crc32(token.encode()) % 768] += 1.0
        norm = math.sqrt(sum(v * v for v in vec))
        return [v / norm for v in vec] if norm else vec


@pytest.fixture
def lexical_embedder(monkeypatch: pytest.MonkeyPatch) -> None:
    emb = _LexicalEmbedder()
    monkeypatch.setattr("services.embedding_service.get_embedding_service", lambda: emb)
    monkeypatch.setattr("services.memory_recall_service.get_embedding_service", lambda: emb)
