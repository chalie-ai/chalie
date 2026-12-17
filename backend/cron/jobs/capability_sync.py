from __future__ import annotations

import logging

from cron.base import IdleGatedJob

logger = logging.getLogger(__name__)


class CapabilitySyncJob(IdleGatedJob):
    """Idle-gated cron job that syncs every connected capability's server."""

    name = "capability_sync"

    def _run(self) -> str:
        from capabilities import load_capabilities  # noqa: PLC0415
        from models.user import User

        synced = []
        for user in User.ordered():
            if user.id is None:
                continue
            for cap in load_capabilities(int(user.id)).values():
                if cap.is_connected():
                    cap.monitor()
                    synced.append(cap.get_id())
        return (
            f"synced: {', '.join(synced)}" if synced else "no connected capabilities"
        )
