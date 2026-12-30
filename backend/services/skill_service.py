from __future__ import annotations

import json
import logging
import os
import re
import shutil
from dataclasses import dataclass
from pathlib import Path
from string import Template

import yaml

from abilities._registry import AbilityRegistry
from services.file_mapper_service import FileMapperService
from services.word_match import haystack, mentions

logger = logging.getLogger(__name__)

SKILL_FILE = "SKILL.md"
MAX_KEYWORDS = 8
MAX_POINTERS = 3
MAX_DESCRIPTION_CHARS = 1024
SKIPPED_DIRS = frozenset({".git", "node_modules", "__pycache__"})

_NAME_LIMIT = 64
_SUMMARY_WORDS = 20
_FRONTMATTER = re.compile(r"\A---[ \t]*\r?\n(.*?)\r?\n---[ \t]*(?:\r?\n|\Z)", re.S)
_COLON_VALUE = re.compile(r"^([ \t]*[A-Za-z][\w-]*):[ \t]+([^'\"\s].*:[ \t].*)$", re.M)
_KEYWORD_SPLIT = re.compile(r"[,\n]+")

_cache: dict[Path, tuple[int, "Skill | None"]] = {}


def normalise_name(text: str) -> str:
    slug = re.sub(r"[^a-z0-9]+", "-", text.strip().lower()).strip("-")
    return slug[:_NAME_LIMIT].rstrip("-")


def normalise_keyword(text: str) -> str:
    return re.sub(r"[\W_]+", "-", text.strip().lower()).strip("-")[:_NAME_LIMIT].rstrip("-")


def parse_keywords(raw: object) -> tuple[str, ...]:
    items = raw if isinstance(raw, list) else _KEYWORD_SPLIT.split(str(raw or ""))
    keywords: list[str] = []
    for item in items:
        keyword = normalise_keyword(str(item))
        if keyword and keyword not in keywords:
            keywords.append(keyword)
    return tuple(keywords[:MAX_KEYWORDS])


def split_frontmatter(text: str) -> tuple[dict[str, object] | None, str]:
    match = _FRONTMATTER.match(text)
    if match is None:
        return {}, text
    try:
        data = yaml.safe_load(match.group(1))
    except yaml.YAMLError:
        data = _quoted_retry(match.group(1))
        if data is None:
            return None, text[match.end():]
    if data is None:
        data = {}
    return (data if isinstance(data, dict) else None), text[match.end():]


def join_frontmatter(front: dict[str, object], body: str) -> str:
    dumped = yaml.safe_dump(front, sort_keys=False, allow_unicode=True, width=1_000_000)
    return f"---\n{dumped}---\n{body}"


def _quoted_retry(block: str) -> object:
    quoted = _COLON_VALUE.sub(lambda m: f"{m.group(1)}: {json.dumps(m.group(2).strip())}", block)
    try:
        return yaml.safe_load(quoted)
    except yaml.YAMLError as exc:
        logger.warning("[SKILLS] frontmatter is not valid YAML: %s", exc)
        return None


def skill_files(folder: Path) -> list[str]:
    found: list[str] = []
    for root, dirs, files in os.walk(folder):
        dirs[:] = [d for d in dirs if d not in SKIPPED_DIRS]
        base = Path(root).relative_to(folder)
        found.extend((base / name).as_posix() for name in files)
    return sorted(found)


def skills_dir() -> Path:
    return FileMapperService.get_data_path("skills")


def bundled_dir() -> Path:
    return FileMapperService.get_backend_path("skills")


@dataclass(frozen=True, slots=True)
class Skill:
    """One Agent Skill: a folder holding a SKILL.md, from data/skills or the bundled set."""

    name: str
    description: str
    keywords: tuple[str, ...]
    folder: Path

    @property
    def file(self) -> Path:
        return self.folder / SKILL_FILE

    @property
    def terms(self) -> tuple[str, ...]:
        return (self.name, *(k for k in self.keywords if k != self.name))

    def summary(self) -> str:
        return " ".join(self.description.split()[:_SUMMARY_WORDS])


@dataclass(frozen=True, slots=True)
class SkillMatch:
    """A skill whose name or keywords appear in a message, with the terms that matched."""

    skill: Skill
    matched: tuple[str, ...]


def load(folder: Path) -> Skill | None:
    file = folder / SKILL_FILE
    try:
        stamp = file.stat().st_mtime_ns
    except OSError:
        return None
    cached = _cache.get(file)
    if cached is not None and cached[0] == stamp:
        return cached[1]
    skill = _parse(folder, file)
    _cache[file] = (stamp, skill)
    return skill


def _parse(folder: Path, file: Path) -> Skill | None:
    name = normalise_name(folder.name)
    if not name:
        logger.warning("[SKILLS] %s has no usable name — skipped", folder)
        return None
    front, _ = split_frontmatter(file.read_text(encoding="utf-8", errors="replace"))
    front = front or {}
    metadata = front.get("metadata")
    keywords = parse_keywords(metadata.get("keywords")) if isinstance(metadata, dict) else ()
    description = " ".join(str(front.get("description") or "").split())
    return Skill(name, description, keywords, folder)


def folders(root: Path) -> list[Path]:
    if not root.is_dir():
        return []
    return sorted(
        path for path in root.iterdir()
        if path.is_dir() and not path.name.startswith(".") and path.name not in SKIPPED_DIRS
    )


def all_skills() -> list[Skill]:
    return [skill for folder in folders(skills_dir()) if (skill := load(folder)) is not None]


def seed_bundled() -> list[str]:
    root = skills_dir()
    root.mkdir(parents=True, exist_ok=True)
    seeded: list[str] = []
    for source in folders(bundled_dir()):
        target = root / source.name
        if target.exists():
            continue
        staging = root / f".{source.name}.seeding"
        shutil.rmtree(staging, ignore_errors=True)
        shutil.copytree(source, staging, ignore=shutil.ignore_patterns(*SKIPPED_DIRS))
        skill_file = staging / SKILL_FILE
        template = Template(skill_file.read_text(encoding="utf-8"))
        abilities = {
            type(ability).__name__: ability.NAME for ability in AbilityRegistry.all()
        }
        skill_file.write_text(
            template.safe_substitute(skills_folder=str(root.resolve()), **abilities),
            encoding="utf-8",
        )
        staging.rename(target)
        seeded.append(source.name)
    if seeded:
        logger.info("[SKILLS] seeded %s into %s", ", ".join(seeded), root)
    return seeded


def find(name: str) -> Skill | None:
    wanted = normalise_name(name)
    return next((skill for skill in all_skills() if skill.name == wanted), None)


def matches(text: str, limit: int = MAX_POINTERS) -> list[SkillMatch]:
    text = haystack(text)
    if not text or limit <= 0:
        return []
    found = [
        SkillMatch(skill, hits)
        for skill in all_skills()
        if (hits := tuple(term for term in skill.terms if mentions(term, text)))
    ]
    found.sort(key=lambda match: (-len(match.matched), match.skill.name))
    return found[:limit]
