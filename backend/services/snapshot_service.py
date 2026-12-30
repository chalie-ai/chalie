import hashlib
import json
import logging
import os
import shutil
import sqlite3
import tempfile
from pathlib import Path
from typing import cast

import pyzipper

from exceptions import SnapshotError
from services.app_version import get_version, version_sort_key
from services.file_mapper_service import FileMapperService
from services.time_utils import utc_now

logger = logging.getLogger(__name__)

_MANIFEST_NAME = "manifest.json"
_MANIFEST_VERSION = 1
_HASH_CHUNK_BYTES = 65536
_AES_BITS = 256
_TS_FORMAT = "%Y%m%dT%H%M%S%fZ"

_SECURE_DIR_MODE = 0o700
_SECURE_FILE_MODE = 0o400
_RESTORE_FAILED_PREFIX = ".restore-failed-"
_PRE_RESTORE_PREFIX = ".pre-restore-"

_KIND_CHALIE_DB = "chalie_db"
_KIND_MCP_TOOLS = "mcp_tools"
_KIND_SECURE = "secure"
_KIND_DOCUMENTS = "documents"
_KIND_ATTACHMENTS = "attachments"
_KIND_SKILLS = "skills"
_KIND_VERSION = "version"

_SINGLE_FILE_DB_KINDS = (_KIND_CHALIE_DB, _KIND_MCP_TOOLS)

_SQLITE_SIDECAR_SUFFIXES = ("-wal", "-shm")

_TREE_KINDS = (_KIND_SECURE, _KIND_DOCUMENTS, _KIND_ATTACHMENTS, _KIND_SKILLS)

_KNOWN_KINDS = frozenset((*_SINGLE_FILE_DB_KINDS, _KIND_VERSION, *_TREE_KINDS))


class SnapshotService:
    """Exports and restores the whole instance as one encrypted, checksummed snapshot zip."""

    def __init__(self) -> None:
        self._fm = FileMapperService

    def _single_file_destination(self, kind: str, snapshot_version: str | None) -> Path:
        routes = {
            _KIND_CHALIE_DB: self._restored_database_path(snapshot_version),
            _KIND_MCP_TOOLS: self._fm.get_mcp_tools_db_path(),
        }
        return routes[kind]

    def _restored_database_path(self, snapshot_version: str | None) -> Path:
        if snapshot_version is None:
            return self._fm.get_legacy_db_path()
        return self._fm.get_versioned_db_path(snapshot_version)

    def _live_main_databases(self) -> list[Path]:
        legacy = self._fm.get_legacy_db_path()
        return ([legacy] if legacy.exists() else []) + sorted(
            path
            for path in self._fm.get_data_path().glob("*")
            if self._fm.version_from_db_path(path) is not None
        )

    def _tree_root(self, kind: str) -> Path:
        roots = {
            _KIND_SECURE: self._fm.get_secure_dir(),
            _KIND_DOCUMENTS: self._fm.get_documents_path(),
            _KIND_ATTACHMENTS: self._fm.get_attachments_path(),
            _KIND_SKILLS: self._fm.get_data_path("skills"),
        }
        return roots[kind]

    def _destination_for(self, entry: dict[str, object], snapshot_version: str | None) -> Path:
        kind = cast(str, entry["kind"])
        if kind in _TREE_KINDS:
            return self._tree_root(kind) / cast(str, entry["rel"])
        return self._single_file_destination(kind, snapshot_version)

    @staticmethod
    def _sha256(path: Path) -> str:
        digest = hashlib.sha256()
        with open(path, "rb") as fh:
            for chunk in iter(lambda: fh.read(_HASH_CHUNK_BYTES), b""):
                digest.update(chunk)
        return digest.hexdigest()

    @staticmethod
    def _wal_fold(src: Path, dst: Path) -> None:
        src_conn = sqlite3.connect(str(src))
        dst_conn = sqlite3.connect(str(dst))
        try:
            src_conn.backup(dst_conn)
        finally:
            dst_conn.close()
            src_conn.close()

    def export(self, password: str | None) -> Path:
        workspace = Path(tempfile.mkdtemp(prefix="chalie-snapshot-"))
        staged = workspace / "snapshot"
        staged.mkdir(parents=True, exist_ok=True)

        manifest = self._assemble_export(staged)
        (staged / _MANIFEST_NAME).write_text(
            json.dumps(manifest, indent=2), encoding="utf-8"
        )

        stamp = utc_now().strftime(_TS_FORMAT)
        zip_path = workspace / f"chalie-snapshot-{stamp}.zip"
        self._write_zip(staged, zip_path, manifest, password)
        return zip_path

    def _assemble_export(self, staged: Path) -> dict[str, object]:
        entries: list[dict[str, object]] = []
        self._stage_single_file_dbs(staged, entries)
        self._stage_trees(staged, entries)
        self._stage_version(staged, entries)
        return {"version": _MANIFEST_VERSION, "artifacts": entries}

    def _stage_single_file_dbs(self, staged: Path, entries: list[dict[str, object]]) -> None:
        sources = {
            _KIND_CHALIE_DB: self._fm.get_db_path(),
            _KIND_MCP_TOOLS: self._fm.get_mcp_tools_db_path(),
        }
        for kind in _SINGLE_FILE_DB_KINDS:
            src = sources[kind]
            if not src.exists():
                continue
            arcname = f"{kind}/{src.name}"
            target = staged / arcname
            target.parent.mkdir(parents=True, exist_ok=True)
            self._wal_fold(src, target)
            entries.append(self._entry(kind, arcname, target))

    def _stage_trees(self, staged: Path, entries: list[dict[str, object]]) -> None:
        for kind in _TREE_KINDS:
            root = self._tree_root(kind)
            if not root.is_dir():
                continue
            for item in root.rglob("*"):
                if not item.is_file():
                    continue
                rel = item.relative_to(root).as_posix()
                arcname = f"{kind}/{rel}"
                target = staged / arcname
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(item, target)
                entries.append(self._entry(kind, arcname, target, rel=rel))

    def _stage_version(self, staged: Path, entries: list[dict[str, object]]) -> None:
        src = self._fm.get_version_path()
        if not src.exists():
            return
        arcname = f"{_KIND_VERSION}/{src.name}"
        target = staged / arcname
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, target)
        entries.append(self._entry(_KIND_VERSION, arcname, target))

    def _entry(self, kind: str, arcname: str, staged_file: Path, rel: str | None = None) -> dict[str, object]:
        entry: dict[str, object] = {"kind": kind, "arcname": arcname, "sha256": self._sha256(staged_file)}
        if rel is not None:
            entry["rel"] = rel
        return entry

    def _write_zip(self, staged: Path, zip_path: Path, manifest: dict[str, object], password: str | None) -> None:
        with pyzipper.AESZipFile(
            str(zip_path), "w", compression=pyzipper.ZIP_DEFLATED
        ) as zf:
            if password:
                zf.setpassword(password.encode("utf-8"))
                zf.setencryption(pyzipper.WZ_AES, nbits=_AES_BITS)
            zf.writestr(_MANIFEST_NAME, json.dumps(manifest, indent=2))
            for entry in cast(list[dict[str, object]], manifest["artifacts"]):
                zf.write(str(staged / cast(str, entry["arcname"])), cast(str, entry["arcname"]))

    def stage_import(self, zip_path: Path, password: str | None) -> None:
        scratch = Path(tempfile.mkdtemp(
            prefix="stage-", dir=str(self._staging_parent())
        ))
        try:
            self._extract_all(zip_path, scratch, password)
            manifest = self._read_manifest(scratch)
            self._verify_members(scratch, manifest)
            self._guard_restore(scratch, manifest)
            self._commit_staging(scratch)
        except Exception:
            shutil.rmtree(scratch, ignore_errors=True)
            raise

    def _staging_parent(self) -> Path:
        parent = self._fm.get_snapshot_staging_path()
        parent.mkdir(parents=True, exist_ok=True)
        return parent

    def _extract_all(self, zip_path: Path, dest: Path, password: str | None) -> None:
        with pyzipper.AESZipFile(str(zip_path), "r") as zf:
            if password:
                zf.setpassword(password.encode("utf-8"))
            zf.extractall(str(dest))

    def _read_manifest(self, root: Path) -> dict[str, object]:
        manifest_path = root / _MANIFEST_NAME
        if not manifest_path.exists():
            raise SnapshotError("Snapshot is missing manifest.json")
        manifest: dict[str, object] = cast(dict[str, object], json.loads(manifest_path.read_text(encoding="utf-8")))
        if not isinstance(manifest.get("artifacts"), list) or not cast(list[object], manifest["artifacts"]):
            raise SnapshotError("Snapshot manifest declares no artifacts")
        return manifest

    def _verify_members(self, root: Path, manifest: dict[str, object]) -> None:
        for entry in cast(list[dict[str, object]], manifest["artifacts"]):
            member = root / cast(str, entry["arcname"])
            if not member.exists():
                raise SnapshotError(f"Snapshot is missing artifact {cast(str, entry['arcname'])}")
            actual = self._sha256(member)
            if actual != cast(str, entry["sha256"]):
                raise SnapshotError(
                    f"Checksum mismatch for {cast(str, entry['arcname'])}"
                )

    def _guard_restore(self, root: Path, manifest: dict[str, object]) -> None:
        artifacts = cast(list[dict[str, object]], manifest["artifacts"])
        if not any(e["kind"] == _KIND_CHALIE_DB for e in artifacts):
            raise SnapshotError("Snapshot has no main database to restore")

        snapshot_version = self._snapshot_version(root, manifest)
        if snapshot_version is None:
            return

        try:
            snapshot_key = version_sort_key(snapshot_version)
        except ValueError as exc:
            raise SnapshotError(
                f"Snapshot carries an unreadable VERSION ({snapshot_version!r}) "
                "and cannot be restored"
            ) from exc

        running_version = get_version()
        if snapshot_key > version_sort_key(running_version):
            raise SnapshotError(
                f"Snapshot was taken by a newer build ({snapshot_version} > "
                f"{running_version}) and cannot be restored into this one"
            )

    def _snapshot_version(self, root: Path, manifest: dict[str, object]) -> str | None:
        entry = next(
            (
                e
                for e in cast(list[dict[str, object]], manifest["artifacts"])
                if e["kind"] == _KIND_VERSION
            ),
            None,
        )
        if entry is None:
            return None
        return (root / cast(str, entry["arcname"])).read_text(encoding="utf-8").strip()

    def _commit_staging(self, scratch: Path) -> None:
        pending = self._fm.get_pending_restore_path()
        if pending.exists():
            shutil.rmtree(pending)
        os.replace(str(scratch), str(pending))

    @staticmethod
    def apply_pending() -> None:
        fm = FileMapperService
        pending = fm.get_pending_restore_path()
        if not pending.exists():
            return

        svc = SnapshotService()
        try:
            svc._apply_staged(pending)
        except Exception:
            logger.exception("[snapshot] apply_pending failed — live instance left intact")

    def _apply_staged(self, pending: Path) -> None:
        manifest = self._read_manifest(pending)
        self._verify_members(pending, manifest)
        self._swap_in(pending, manifest)

    def _swap_in(self, pending: Path, manifest: dict[str, object]) -> None:
        aside = self._fm.get_data_path(f"{_PRE_RESTORE_PREFIX}{utc_now().strftime(_TS_FORMAT)}")
        aside.mkdir(parents=True, exist_ok=True)
        snapshot_version = self._snapshot_version(pending, manifest)

        moved: list[tuple[Path, Path]] = []
        try:
            for entry in cast(list[dict[str, object]], manifest["artifacts"]):
                if not self._is_restorable(entry):
                    continue
                self._swap_artifact(pending, aside, entry, moved, snapshot_version)
        except Exception:
            self._rollback(moved)
            shutil.rmtree(aside, ignore_errors=True)
            self._quarantine_pending(pending)
            raise

        shutil.rmtree(pending, ignore_errors=True)
        self._reenforce_secure_perms()

    @staticmethod
    def _is_restorable(entry: dict[str, object]) -> bool:
        kind = entry["kind"]
        if kind == _KIND_VERSION:
            logger.info(
                "[snapshot] not restoring the VERSION marker — this build keeps its own "
                "version; the snapshot's names the file its database is restored into"
            )
            return False
        if kind not in _KNOWN_KINDS:
            logger.warning(
                "[snapshot] skipping unknown artifact kind %r (arcname=%s) — "
                "snapshot was exported by a build that declared an artifact "
                "this build no longer restores",
                kind, entry.get("arcname"),
            )
            return False
        return True

    def _reenforce_secure_perms(self) -> None:
        secure_dir = self._fm.get_secure_dir()
        try:
            if secure_dir.is_dir():
                os.chmod(secure_dir, _SECURE_DIR_MODE)
                for backup in self._fm.list_vault_backups():
                    os.chmod(backup, _SECURE_FILE_MODE)
        except OSError:
            logger.exception("[snapshot] could not re-enforce secure-dir perms after restore")

    def _swap_artifact(
        self,
        pending: Path,
        aside: Path,
        entry: dict[str, object],
        moved: list[tuple[Path, Path]],
        snapshot_version: str | None,
    ) -> None:
        staged_file = pending / cast(str, entry["arcname"])
        dest = self._destination_for(entry, snapshot_version)

        if entry["kind"] == _KIND_CHALIE_DB:
            self._clear_main_databases(dest, aside, moved)
        else:
            self._clear_destination(entry, dest, aside, moved)

        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.move(str(staged_file), str(dest))

    def _clear_main_databases(self, dest: Path, aside: Path, moved: list[tuple[Path, Path]]) -> None:
        live_files = self._live_main_databases()
        if dest not in live_files:
            live_files.append(dest)
        for live in live_files:
            self._move_aside(live, aside / _KIND_CHALIE_DB / live.name, moved, sidecars=True)

    def _clear_destination(
        self, entry: dict[str, object], dest: Path, aside: Path, moved: list[tuple[Path, Path]]
    ) -> None:
        self._move_aside(
            dest,
            aside / cast(str, entry["arcname"]),
            moved,
            sidecars=entry["kind"] in _SINGLE_FILE_DB_KINDS,
        )

    def _move_aside(self, live: Path, aside_copy: Path, moved: list[tuple[Path, Path]], sidecars: bool) -> None:
        aside_copy.parent.mkdir(parents=True, exist_ok=True)
        if live.exists():
            shutil.move(str(live), str(aside_copy))
        if sidecars:
            self._move_sidecars(live, aside_copy)
        moved.append((live, aside_copy))

    @staticmethod
    def _move_sidecars(live: Path, aside_copy: Path) -> None:
        for suffix in _SQLITE_SIDECAR_SUFFIXES:
            sidecar = live.parent / f"{live.name}{suffix}"
            if sidecar.exists():
                shutil.move(str(sidecar), str(aside_copy.parent / f"{aside_copy.name}{suffix}"))

    def _rollback(self, moved: list[tuple[Path, Path]]) -> None:
        for live, aside_copy in reversed(moved):
            if live.exists():
                live.unlink()
            if aside_copy.exists():
                live.parent.mkdir(parents=True, exist_ok=True)
                shutil.move(str(aside_copy), str(live))
            for suffix in _SQLITE_SIDECAR_SUFFIXES:
                aside_sidecar = aside_copy.parent / f"{aside_copy.name}{suffix}"
                if aside_sidecar.exists():
                    shutil.move(str(aside_sidecar), str(live.parent / f"{live.name}{suffix}"))

    def _quarantine_pending(self, pending: Path) -> None:
        try:
            failed = self._fm.get_data_path(
                f"{_RESTORE_FAILED_PREFIX}{utc_now().strftime(_TS_FORMAT)}"
            )
            os.replace(str(pending), str(failed))
        except Exception:
            logger.exception("[snapshot] could not quarantine the failed staged restore")
