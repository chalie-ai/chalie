from __future__ import annotations

import atexit
import logging
import queue
import threading
import time
from concurrent.futures import Future
from typing import Callable, cast

from tools.browser import tabs
from tools.browser.cdp import Browser

logger = logging.getLogger(__name__)

_IDLE_TTL = 300
_QUEUE_POLL = 30


class BrowserPool:
    """Dedicated-thread browser pool.  Thread-safe facade for the browser."""

    def __init__(self) -> None:
        self._queue: queue.Queue[object] = queue.Queue()
        self._thread: threading.Thread | None = None
        self._lock = threading.Lock()
        self._running = False
        self._ops_total = 0
        self._ops_failed = 0
        self._browser_launches = 0

    def submit(self, fn: Callable[..., object], *args: object, **kwargs: object) -> Future[object]:
        self._ensure_thread()
        future: Future[object] = Future()
        self._queue.put((fn, args, kwargs, future))
        return future

    def execute(self, fn: Callable[..., object], *args: object, timeout: float = 60, **kwargs: object) -> object:
        return self.submit(fn, *args, **kwargs).result(timeout=timeout)

    def shutdown(self) -> None:
        self._running = False
        try:
            self._queue.put_nowait(None)
        except queue.Full:
            pass

    def status(self) -> dict[str, object]:
        return {
            "thread_alive": self._thread is not None and self._thread.is_alive(),
            "queue_depth": self._queue.qsize(),
            "ops_total": self._ops_total,
            "ops_failed": self._ops_failed,
            "browser_launches": self._browser_launches,
        }

    def _ensure_thread(self) -> None:
        with self._lock:
            if self._thread is None or not self._thread.is_alive():
                self._running = True
                self._thread = threading.Thread(
                    target=self._loop,
                    name="browser-pool",
                    daemon=True,
                )
                self._thread.start()
                logger.info("[BROWSER POOL] Dedicated thread started")

    def _loop(self) -> None:
        browser: Browser | None = None
        last_used = time.time()

        while self._running:
            try:
                item = self._queue.get(timeout=_QUEUE_POLL)
            except queue.Empty:
                if browser is not None and (time.time() - last_used) > _IDLE_TTL and not tabs.busy():
                    logger.info("[BROWSER POOL] Idle timeout — closing browser")
                    _close(browser)
                    browser = None
                continue

            if item is None:
                break

            fn, args, kwargs, future = cast(
                "tuple[Callable[..., object], tuple[object, ...], dict[str, object], Future[object]]",
                item,
            )

            try:
                if browser is None or not browser.connected:
                    if browser is not None:
                        logger.warning("[BROWSER POOL] Browser disconnected — re-launching")
                        _close(browser)
                    try:
                        browser = Browser()
                    except Exception as e:
                        logger.error("[BROWSER POOL] Chromium launch failed: %s", e)
                        raise
                    self._browser_launches += 1
                    logger.info("[BROWSER POOL] Chromium launched")

                last_used = time.time()
                self._ops_total += 1
                future.set_result(fn(browser, *args, **kwargs))

            except Exception as e:
                self._ops_failed += 1
                future.set_exception(e)

        if browser is not None:
            _close(browser)
        logger.info("[BROWSER POOL] Thread stopped")


def _close(browser: Browser) -> None:
    browser.close()
    tabs.drop(browser)


_pool: BrowserPool | None = None
_pool_lock = threading.Lock()


def get_pool() -> BrowserPool:
    global _pool
    if _pool is None:
        with _pool_lock:
            if _pool is None:
                _pool = BrowserPool()
                atexit.register(_pool.shutdown)
    return _pool


def shutdown() -> None:
    if _pool is not None:
        _pool.shutdown()
