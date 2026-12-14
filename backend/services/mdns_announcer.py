import ipaddress
import logging
import socket
from typing import TYPE_CHECKING

from services.app_version import get_version

if TYPE_CHECKING:
    from zeroconf import ServiceInfo, Zeroconf

logger = logging.getLogger(__name__)

_SERVICE_TYPE = "_chalie._tcp.local."


class MdnsAnnouncer:
    def __init__(self, host: str, port: int, scheme: str, domain: str | None = None) -> None:
        self._host = host
        self._port = port
        self._scheme = scheme
        self._domain = domain
        self._info: ServiceInfo | None = None
        self._zeroconf: Zeroconf | None = None

    def start(self) -> None:
        try:
            bind = ipaddress.ip_address(self._host)
            reachable = not bind.is_loopback
        except ValueError:
            bind = None
            reachable = self._host.lower() != "localhost"
        if not reachable:
            logger.info("[mDNS] Bound to %s — nothing to announce on the network", self._host)
            return

        instance = socket.gethostname().split(".")[0]
        try:
            from zeroconf import ServiceInfo, Zeroconf

            addresses = _advertised_addresses(bind)
            info = ServiceInfo(
                _SERVICE_TYPE,
                f"Chalie on {instance}.{_SERVICE_TYPE}",
                parsed_addresses=addresses,
                port=self._port,
                properties=_properties(self._scheme, self._domain),
                server=f"{instance}.local.",
            )
            self._info = info
            self._zeroconf = Zeroconf()
            self._zeroconf.register_service(info, allow_name_change=True)
            logger.info(
                "[mDNS] Announcing %s on port %d at %s",
                info.name,
                self._port,
                ", ".join(addresses) or "no address of its own",
            )
        except Exception as exc:
            logger.warning("[mDNS] Announcement failed, server runs without it: %s", exc)
            self._close()

    def stop(self) -> None:
        try:
            if self._info is not None and self._zeroconf is not None:
                self._zeroconf.unregister_service(self._info)
        except Exception as exc:
            logger.warning("[mDNS] Goodbye not sent: %s", exc)
        finally:
            self._close()

    def _close(self) -> None:
        zc = self._zeroconf
        self._info = None
        self._zeroconf = None
        if zc is None:
            return
        try:
            zc.close()
        except Exception as exc:
            logger.warning("[mDNS] Failed to close the announcer: %s", exc)


def _properties(scheme: str, domain: str | None) -> dict[str, str]:
    properties = {"version": get_version(), "path": "/", "scheme": scheme}
    if domain:
        properties["domain"] = domain
    return properties


def _advertised_addresses(
    bind: "ipaddress.IPv4Address | ipaddress.IPv6Address | None",
) -> list[str]:
    if bind is not None and not bind.is_unspecified:
        return [str(bind)]
    machine = _machine_addresses()
    if bind is None or bind.version != 4:
        return machine
    return [str(address) for address in machine if ipaddress.ip_address(address).version == 4]


def _machine_addresses() -> list[str]:
    from ifaddr import get_adapters

    found: list[str] = []
    for adapter in get_adapters():
        for ip in adapter.ips:
            address = ipaddress.ip_address(ip.ip if isinstance(ip.ip, str) else ip.ip[0])
            written = str(address)
            if address.is_loopback or address.is_link_local or written in found:
                continue
            found.append(written)
    return found
