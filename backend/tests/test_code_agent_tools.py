# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0


from __future__ import annotations

import os
import shutil
from pathlib import Path

import pytest

from abilities.delete import DeleteAbility
from abilities.make_dir import MakeDirAbility
from abilities.move import MoveAbility
from abilities.run_script import RunScriptAbility
from abilities.set_permissions import SetPermissionsAbility
from configs.enums.param_key import Keys
from contracts.params.delete_params_bag import DeleteParamsBag
from contracts.params.make_dir_params_bag import MakeDirParamsBag
from contracts.params.move_params_bag import MoveParamsBag
from contracts.params.set_permissions_params_bag import SetPermissionsParamsBag
from contracts.params.run_script_params_bag import RunScriptParamsBag
from tests._tool_result_harness import built

pytestmark = pytest.mark.unit

_HAS_DENO = shutil.which("deno") is not None


def test_make_dir_creates_a_directory_with_parents(tmp_path: Path) -> None:
    target = tmp_path / "outer" / "inner"

    result = MakeDirAbility().run(built(MakeDirParamsBag.from_params({
        Keys.path: str(target),
    })))

    assert result.status == "success"
    assert target.is_dir()
    assert (tmp_path / "outer").is_dir()


def test_make_dir_makes_a_directory_not_a_file(tmp_path: Path) -> None:
    target = tmp_path / "no_trailing_slash"

    result = MakeDirAbility().run(built(MakeDirParamsBag.from_params({
        Keys.path: str(target),
    })))

    assert result.status == "success"
    assert target.is_dir()
    assert not target.is_file()


def test_make_dir_refuses_an_existing_path(tmp_path: Path) -> None:
    existing_dir = tmp_path / "already"
    existing_dir.mkdir()
    existing_file = tmp_path / "occupied.txt"
    existing_file.write_text("content", encoding="utf-8")

    for path in (existing_dir, existing_file):
        result = MakeDirAbility().run(built(MakeDirParamsBag.from_params({
            Keys.path: str(path),
        })))
        assert result.status == "error", path
        assert result.code == "already-exists", path

    assert existing_file.read_text(encoding="utf-8") == "content"


def test_make_dir_requires_an_absolute_path(tmp_path: Path) -> None:
    assert tmp_path is not None

    result = MakeDirAbility().run(built(MakeDirParamsBag.from_params({
        Keys.path: "relative/dir",
    })))

    assert result.status == "error"
    assert result.code == "invalid-path"


def test_delete_removes_a_file(tmp_path: Path) -> None:
    target = tmp_path / "to_delete.txt"
    target.write_text("content", encoding="utf-8")

    result = DeleteAbility().run(built(DeleteParamsBag.from_params({
        Keys.path: str(target),
    })))
    assert result.status == "success"
    assert not target.exists()

    missing = DeleteAbility().run(built(DeleteParamsBag.from_params({
        Keys.path: str(target),
    })))
    assert missing.status == "error"
    assert missing.code == "not-found"


def test_delete_removes_a_folder_recursively(tmp_path: Path) -> None:
    target = tmp_path / "tree"
    (target / "nested").mkdir(parents=True)
    (target / "nested" / "leaf.txt").write_text("content", encoding="utf-8")

    result = DeleteAbility().run(built(DeleteParamsBag.from_params({
        Keys.path: str(target),
    })))

    assert result.status == "success"
    assert not target.exists()


def test_set_permissions_changes_the_mode_on_disk(tmp_path: Path) -> None:
    target = tmp_path / "perm_file.txt"
    target.write_text("content", encoding="utf-8")

    result = SetPermissionsAbility().run(built(SetPermissionsParamsBag.from_params({
        Keys.path: str(target),
        Keys.permission_code: "0755",
    })))
    assert result.status == "success"

    mode = os.stat(target).st_mode & 0o7777
    assert mode == 0o755


def test_set_permissions_rejects_a_bad_code_before_touching_the_file(
    tmp_path: Path,
) -> None:
    target = tmp_path / "perm_file.txt"
    target.write_text("content", encoding="utf-8")
    os.chmod(target, 0o644)

    result = SetPermissionsAbility().run(built(SetPermissionsParamsBag.from_params({
        Keys.path: str(target),
        Keys.permission_code: "99999",
    })))

    assert result.status == "error"
    assert result.code == "invalid-param"
    assert os.stat(target).st_mode & 0o7777 == 0o644


def test_set_permissions_on_a_missing_path_is_not_found(tmp_path: Path) -> None:
    result = SetPermissionsAbility().run(built(SetPermissionsParamsBag.from_params({
        Keys.path: str(tmp_path / "nope.txt"),
        Keys.permission_code: "0644",
    })))

    assert result.status == "error"
    assert result.code == "not-found"


def test_move_file(tmp_path: Path) -> None:
    src = tmp_path / "source.txt"
    dst = tmp_path / "dest.txt"
    src.write_text("hello world", encoding="utf-8")

    result = MoveAbility().run(built(MoveParamsBag.from_params({
        Keys.current_path: str(src),
        Keys.new_path: str(dst),
    })))

    assert result.status == "success"
    assert not src.exists()
    assert dst.exists()
    assert dst.read_text(encoding="utf-8") == "hello world"


@pytest.mark.skipif(not _HAS_DENO, reason="deno is not installed on this machine")
def test_run_script_success(tmp_path: Path) -> None:
    script = tmp_path / "hello.ts"
    script.write_text(
        'console.log("chalie-test-marker-42", Deno.args.join("|"));\n', encoding="utf-8"
    )

    result = RunScriptAbility().run(built(RunScriptParamsBag.from_params({
        Keys.path: str(script),
        Keys.args: ["alpha", "--beta=2"],
    })))

    assert result.status == "success"
    body = result.body
    assert isinstance(body, dict)
    assert body["exit_code"] == 0
    assert "chalie-test-marker-42 alpha|--beta=2" in body["stdout"]


def test_run_script_errors(tmp_path: Path) -> None:
    (tmp_path / "notes.txt").write_text("not a script", encoding="utf-8")

    not_ts = RunScriptAbility().run(
        built(RunScriptParamsBag.from_params({Keys.path: str(tmp_path / "notes.txt")}))
    )
    assert not_ts.status == "error"
    assert not_ts.code == "unsupported-file-type"

    relative = RunScriptAbility().run(built(RunScriptParamsBag.from_params({Keys.path: "hello.ts"})))
    assert relative.status == "error"
    assert relative.code == "invalid-path"
