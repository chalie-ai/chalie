import logging
import socket
import threading
from collections.abc import Callable, Mapping, MutableMapping
from typing import Protocol, runtime_checkable

logger = logging.getLogger(__name__)

_CONNECTED = ("connection.connect_tcp.complete", "connection.start_tls.complete")
_TLS_STARTED = "connection.start_tls.started"
_TLS_ENDED = ("connection.start_tls.complete", "connection.start_tls.failed")


class _Request(Protocol):
    @property
    def extensions(self) -> MutableMapping[str, object]: ...


@runtime_checkable
class _Stream(Protocol):
    def get_extra_info(self, info: str) -> object: ...


class SocketAbort:
    """Lets another thread end an HTTP call blocked on a socket read."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._sockets: list[socket.socket] = []
        self._handshake: socket.socket | None = None
        self._aborted = threading.Event()

    def hooks(self) -> dict[str, list[Callable[[_Request], None]]]:
        return {"request": [self._on_request]}

    def _on_request(self, request: _Request) -> None:
        with self._lock:
            self._raise_if_aborted()
        request.extensions["trace"] = self._trace

    def _trace(self, name: str, info: Mapping[str, object]) -> None:
        with self._lock:
            if name in _TLS_ENDED and self._handshake is not None:
                self._handshake.close()
                self._handshake = None
            self._raise_if_aborted()
            if name == _TLS_STARTED and self._sockets and self._sockets[-1].fileno() != -1:
                plain = self._sockets[-1]
                self._handshake = socket.fromfd(plain.fileno(), plain.family, plain.type)
            if name in _CONNECTED:
                stream = info.get("return_value")
                if isinstance(stream, _Stream):
                    sock = stream.get_extra_info("socket")
                    if isinstance(sock, socket.socket):
                        self._sockets.append(sock)

    def wait(self, seconds: float) -> None:
        self._aborted.wait(seconds)
        self._raise_if_aborted()

    def _raise_if_aborted(self) -> None:
        if self._aborted.is_set():
            raise ConnectionAbortedError("call aborted")

    def abort(self) -> None:
        with self._lock:
            self._aborted.set()
            live = [sock for sock in self._sockets if sock.fileno() != -1]
            if self._handshake is not None:
                live.append(self._handshake)
            for sock in live:
                try:
                    socket.socket.shutdown(sock, socket.SHUT_RDWR)
                except OSError as exc:
                    logger.debug("socket shutdown on abort failed: %s", exc)
