import logging
import os
import shutil
import subprocess

import runtime_config
from services.file_mapper_service import FileMapperService

logger = logging.getLogger(__name__)

_CLI_NAME = "chalie"
_CLI_COMMAND = "update"
_UPDATE_LOG_NAME = "update.log"
_CLI_INSTALL_PATHS = ("~/.local/bin/chalie", "/usr/local/bin/chalie")


class UpdateService:
    """Launches the installer's ``chalie update`` CLI in its own session, detached from this process."""

    @staticmethod
    def cli_path() -> str | None:
        path = shutil.which(_CLI_NAME)
        if path:
            return path
        for candidate in _CLI_INSTALL_PATHS:
            expanded = os.path.expanduser(candidate)
            if os.path.isfile(expanded) and os.access(expanded, os.X_OK):
                return expanded
        return None

    @staticmethod
    def serving_args() -> list[str]:
        return [
            f"--{key}={value}"
            for key in ("port", "host")
            if (value := runtime_config.get(key)) is not None
        ]

    @staticmethod
    def start() -> bool:
        cli = UpdateService.cli_path()
        if cli is None:
            logger.warning("[UPDATE] No `%s` command on this server — update not started", _CLI_NAME)
            return False
        log_path = FileMapperService.get_data_path(_UPDATE_LOG_NAME)
        try:
            log_path.parent.mkdir(parents=True, exist_ok=True)
            with open(log_path, "a") as log_file:
                proc = subprocess.Popen(
                    [cli, _CLI_COMMAND, *UpdateService.serving_args()],
                    stdin=subprocess.DEVNULL,
                    stdout=log_file,
                    stderr=log_file,
                    start_new_session=True,
                    close_fds=True,
                )
        except OSError as exc:
            logger.error("[UPDATE] Failed to launch `%s %s`: %s", cli, _CLI_COMMAND, exc)
            return False
        logger.info("[UPDATE] Launched `%s %s` (pid %s) → %s", cli, _CLI_COMMAND, proc.pid, log_path)
        return True
