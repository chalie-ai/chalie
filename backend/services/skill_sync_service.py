from __future__ import annotations

import hashlib
import json
import logging
import shutil
from collections.abc import Callable
from pathlib import Path

from configs.channels.skill_passes import SkillDescriptionConfig, SkillKeywordsConfig
from contracts.constants.auth import MASTER_USER_ID
from models.machine_state import MachineStateRow
from services.background_turn import BackgroundThread
from services.llm_service import _strip_think_blocks
from services.skill_service import (
    MAX_DESCRIPTION_CHARS,
    SKILL_FILE,
    SKIPPED_DIRS,
    Skill,
    all_skills,
    folders,
    join_frontmatter,
    load,
    normalise_name,
    parse_keywords,
    skill_files,
    skills_dir,
    split_frontmatter,
)

_LOG = "[SKILLS]"
_SOURCE = "skill_sync_job"
_IMPORTED_KEY = "skill_sync:imported"
_ATTEMPTED_KEY = "skill_sync:attempted"

_KEYWORDS = BackgroundThread(SkillKeywordsConfig, _LOG, _SOURCE)
_DESCRIPTION = BackgroundThread(SkillDescriptionConfig, _LOG, _SOURCE)

logger = logging.getLogger(__name__)


def inbox_dir() -> Path:
    return Path.home() / ".agents" / "skills"


def _signature(folder: Path) -> str:
    digest = hashlib.sha256()
    for rel in skill_files(folder):
        stat = (folder / rel).stat()
        digest.update(f"{rel}\0{stat.st_size}\0{stat.st_mtime_ns}\n".encode())
    return digest.hexdigest()


def _read_state(key: str) -> dict[str, str]:
    row = MachineStateRow.newest_active_by_key(MASTER_USER_ID, key)
    if row is None or not row.value:
        return {}
    try:
        value = json.loads(row.value)
    except ValueError:
        logger.error("%s state %s is not JSON — starting over", _LOG, key)
        return {}
    return {str(k): str(v) for k, v in value.items()} if isinstance(value, dict) else {}


def _write_state(key: str, value: dict[str, str]) -> None:
    MachineStateRow.store(MASTER_USER_ID, key=key, value=json.dumps(value, sort_keys=True), source=_SOURCE)


class SkillSyncService:
    """Imports skills from ~/.agents/skills into data/skills and fills in missing keywords and descriptions."""

    def __init__(self) -> None:
        self._imported: dict[str, str] | None = None
        self._attempted: dict[str, str] | None = None

    def imported(self) -> dict[str, str]:
        if self._imported is None:
            self._imported = _read_state(_IMPORTED_KEY)
        return self._imported

    def attempted(self) -> dict[str, str]:
        if self._attempted is None:
            self._attempted = _read_state(_ATTEMPTED_KEY)
        return self._attempted

    def changed_inbox(self) -> dict[Path, str]:
        seen = self.imported()
        changed: dict[Path, str] = {}
        for folder in folders(inbox_dir()):
            if not (folder / SKILL_FILE).is_file():
                continue
            signature = _signature(folder)
            if seen.get(folder.name) != signature:
                changed[folder] = signature
        return changed

    def pending(self) -> list[Skill]:
        tried = self.attempted()
        return [
            skill for skill in all_skills()
            if (not skill.keywords or not skill.description)
            and tried.get(skill.name) != str(skill.file.stat().st_mtime_ns)
        ]

    def import_inbox(self, changed: dict[Path, str]) -> list[str]:
        names: list[str] = []
        seen = self.imported()
        try:
            for folder, signature in changed.items():
                seen[folder.name] = signature
                try:
                    name = self._import(folder)
                except OSError:
                    logger.exception("%s could not import %s", _LOG, folder)
                    continue
                if name:
                    names.append(name)
        finally:
            _write_state(_IMPORTED_KEY, seen)
        return names

    def _import(self, source: Path) -> str | None:
        front, body = split_frontmatter((source / SKILL_FILE).read_text(encoding="utf-8", errors="replace"))
        name = normalise_name(str((front or {}).get("name") or source.name))
        if not name:
            logger.warning("%s %s has no usable name — not imported", _LOG, source)
            return None
        target = skills_dir() / name
        staging = skills_dir() / f".{name}.importing"
        shutil.rmtree(staging, ignore_errors=True)
        shutil.copytree(source, staging, ignore=shutil.ignore_patterns(*SKIPPED_DIRS))
        if front is None:
            logger.warning("%s %s has frontmatter that is not valid YAML — copied as it is", _LOG, source)
        else:
            front["name"] = name
            previous = load(target)
            if previous is not None:
                self._carry_over(front, previous)
            (staging / SKILL_FILE).write_text(join_frontmatter(front, body), encoding="utf-8")
        if target.exists():
            shutil.rmtree(target)
        staging.rename(target)
        logger.info("%s imported %s from %s", _LOG, name, source)
        return name

    @staticmethod
    def _carry_over(front: dict[str, object], previous: Skill) -> None:
        if not str(front.get("description") or "").strip() and previous.description:
            front["description"] = previous.description
        metadata = front.get("metadata")
        if isinstance(metadata, dict) and parse_keywords(metadata.get("keywords")):
            return
        if previous.keywords:
            front["metadata"] = {**(metadata if isinstance(metadata, dict) else {}), "keywords": ", ".join(previous.keywords)}

    def fill_in(self, skills: list[Skill]) -> list[str]:
        done: list[str] = []
        tried = self.attempted()
        try:
            for skill in skills:
                try:
                    self._fill(skill)
                except OSError:
                    logger.exception("%s could not fill in %s", _LOG, skill.name)
                final = load(skill.folder)
                if final is None:
                    continue
                tried[final.name] = str(final.file.stat().st_mtime_ns)
                if final.keywords and final.description:
                    done.append(final.name)
        finally:
            _write_state(_ATTEMPTED_KEY, tried)
        return done

    def _fill(self, skill: Skill) -> None:
        if not skill.description:
            self._pass(skill, _DESCRIPTION, "description", self._set_description)
        current = load(skill.folder)
        if current is not None and not current.keywords:
            self._pass(current, _KEYWORDS, "keywords", self._set_keywords)

    @staticmethod
    def _pass(
        skill: Skill,
        thread: BackgroundThread,
        label: str,
        save: Callable[[dict[str, object], str], bool],
    ) -> None:
        text = skill.file.read_text(encoding="utf-8", errors="replace")
        front, body = split_frontmatter(text)
        if front is None:
            logger.warning("%s %s has frontmatter that is not valid YAML — left as it is", _LOG, skill.name)
            return
        mp = thread.run(text)
        if not thread.completed(mp, f"{label} pass for {skill.name}"):
            return
        reply = _strip_think_blocks(mp.result())[0].strip()
        if not save(front, reply):
            logger.warning("%s %s pass for %s gave nothing usable: %r", _LOG, label, skill.name, reply[:200])
            return
        skill.file.write_text(join_frontmatter(front, body), encoding="utf-8")
        logger.info("%s wrote %s for %s", _LOG, label, skill.name)

    @staticmethod
    def _set_description(front: dict[str, object], reply: str) -> bool:
        description = " ".join(reply.strip("`\"' ").split())[:MAX_DESCRIPTION_CHARS]
        if not description:
            return False
        front["description"] = description
        return True

    @staticmethod
    def _set_keywords(front: dict[str, object], reply: str) -> bool:
        keywords = parse_keywords(reply.replace("`", "").replace("- ", "\n"))
        if not keywords:
            return False
        metadata = front.get("metadata")
        front["metadata"] = {**(metadata if isinstance(metadata, dict) else {}), "keywords": ", ".join(keywords)}
        return True
