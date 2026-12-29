from __future__ import annotations

import html
import json
import re
import threading
import time
from collections.abc import Sequence
from concurrent.futures import ThreadPoolExecutor
from dataclasses import replace
from datetime import UTC, datetime
from functools import cache
from pathlib import Path
from urllib.parse import quote, quote_plus, unquote, urljoin, urlsplit

import requests
from lxml import etree
from lxml import html as lxml_html

from exceptions import SearchEngineError
from services.web_fetch import BROWSER, DOWNLOAD, fetch_page
from tools.search.engine import Engine
from tools.search.search_result import SearchResult

_ENGINES_FILE = Path(__file__).with_name("engines.json")

_DEFAULT_COUNTRY = "US"
_LIBRARY_EMPTY = "No results found."
_NOTHING_BACK = "it returned nothing: no image matched, or the image service refused the request"

_COUNTRY_CODES: dict[str, str] = {
    "united states": "US", "united kingdom": "GB", "malta": "MT",
    "germany": "DE", "france": "FR", "japan": "JP", "canada": "CA",
    "australia": "AU", "italy": "IT", "spain": "ES", "netherlands": "NL",
    "ireland": "IE", "india": "IN", "brazil": "BR", "mexico": "MX",
    "qatar": "QA", "south africa": "ZA", "new zealand": "NZ",
    "singapore": "SG", "hong kong": "HK", "sweden": "SE",
    "norway": "NO", "denmark": "DK", "finland": "FI", "switzerland": "CH",
    "austria": "AT", "belgium": "BE", "portugal": "PT", "poland": "PL",
    "israel": "IL", "south korea": "KR", "taiwan": "TW",
    "united arab emirates": "AE", "saudi arabia": "SA",
}

_PLACEHOLDER = re.compile(r"\{([^{}]+)\}")
_BLOCK_TAG = re.compile(r"<(?=/?(?:p|br|li|div|jats:p|jats:title)\b)", re.IGNORECASE)
_ISO_TIMESTAMP = re.compile(r"\d{4}-\d{2}-\d{2}T")
_EPOCH = re.compile(r"\d{9,10}")

_pause_locks: dict[str, threading.Lock] = {}
_last_call: dict[str, float] = {}


@cache
def load_engines() -> dict[str, Engine]:
    entries: list[dict[str, object]] = json.loads(_ENGINES_FILE.read_text(encoding="utf-8"))
    return {engine.name: engine for engine in map(Engine.from_entry, entries)}


@cache
def load_categories() -> dict[str, tuple[Engine, ...]]:
    categories: dict[str, tuple[Engine, ...]] = {}
    for engine in load_engines().values():
        if engine.category:
            categories[engine.category] = (*categories.get(engine.category, ()), engine)
    return categories


def country_code(location_name: str) -> str:
    country = location_name.rsplit(",", 1)[-1].strip().lower()
    return _COUNTRY_CODES.get(country, _DEFAULT_COUNTRY)


def search(name: str, query: str, country: str = _DEFAULT_COUNTRY) -> list[SearchResult]:
    engine = load_engines()[name]
    _wait_turn(engine)
    if engine.reply == "ddgs_images":
        return _read_library(engine, query)
    address = engine.request.replace("{query}", quote_plus(query)).replace("{country}", quote(country))
    try:
        text, content_type = fetch_page(address, profile=DOWNLOAD if engine.identify else BROWSER, verify=True)
    except requests.HTTPError as exc:
        status = "unknown" if exc.response is None else exc.response.status_code
        raise _failure(engine, f"HTTP status {status}") from exc
    except requests.RequestException as exc:
        raise _failure(engine, f"no reply ({type(exc).__name__})") from exc

    try:
        if engine.reply == "json":
            return _read_json(engine, address, text, content_type)
        return _read_document(engine, address, text, content_type)
    except (RecursionError, ValueError, etree.LxmlError) as exc:
        raise _failure(engine, f"the reply could not be read ({type(exc).__name__})") from exc


def search_category(category: str, query: str, country: str) -> tuple[list[SearchResult], list[str]]:
    engines = load_categories()[category]
    with ThreadPoolExecutor(max_workers=len(engines)) as pool:
        calls = [pool.submit(search, engine.name, query, country) for engine in engines]
    replies: list[list[SearchResult]] = []
    failures: list[str] = []
    for call in calls:
        try:
            replies.append(call.result())
        except SearchEngineError as exc:
            failures.append(str(exc))
    if not replies:
        raise SearchEngineError(" ".join(failures))
    return _merge(replies), failures


def _merge(replies: Sequence[Sequence[SearchResult]]) -> list[SearchResult]:
    found: dict[tuple[str, str, str], list[tuple[int, int, SearchResult]]] = {}
    for engine_order, reply in enumerate(replies):
        for position, result in enumerate(reply):
            found.setdefault(_link_key(result.url), []).append((position, engine_order, result))
    links = [sorted(occurrences, key=lambda occurrence: occurrence[:2]) for occurrences in found.values()]
    links.sort(key=lambda link: (-len({engine_order for _, engine_order, _ in link}), link[0][:2]))
    return [_combined([result for _, _, result in link]) for link in links]


def _link_key(url: str) -> tuple[str, str, str]:
    parts = urlsplit(url)
    return parts.netloc.lower().removeprefix("www."), parts.path.rstrip("/"), parts.query


def _combined(occurrences: Sequence[SearchResult]) -> SearchResult:
    return replace(
        occurrences[0],
        date=next((result.date for result in occurrences if result.date), ""),
        snippet=next((result.snippet for result in occurrences if result.snippet), ""),
    )


def _wait_turn(engine: Engine) -> None:
    if not engine.pause:
        return
    with _pause_locks.setdefault(engine.name, threading.Lock()):
        delay = _last_call.get(engine.name, float("-inf")) + engine.pause - time.monotonic()
        if delay > 0:
            time.sleep(delay)
        _last_call[engine.name] = time.monotonic()


def _failure(engine: Engine, reason: str) -> SearchEngineError:
    return SearchEngineError(f"Engine {engine.name} failed: {reason}.")


def _read_library(engine: Engine, query: str) -> list[SearchResult]:
    from ddgs import DDGS  # noqa: PLC0415
    from ddgs.exceptions import DDGSException  # noqa: PLC0415

    try:
        records: list[object] = list(DDGS().images(query, max_results=10))
    except DDGSException as exc:
        if str(exc) == _LIBRARY_EMPTY:
            raise _failure(engine, _NOTHING_BACK) from exc
        raise _failure(engine, f"the library call broke with {type(exc).__name__}: {exc}") from exc
    return _results(engine, "", records)


def _read_json(engine: Engine, address: str, text: str, content_type: str) -> list[SearchResult]:
    try:
        reply: object = json.loads(text)
    except ValueError as exc:
        raise _failure(engine, f"the reply was {content_type or 'untyped'}, not JSON") from exc

    records = _dig(reply, engine.items) if engine.items else reply
    if not isinstance(records, list):
        if records is None and engine.empty and _dig(reply, engine.empty):
            return []
        error = reply.get("error") if isinstance(reply, dict) else None
        detail = f" (error: {json.dumps(error)})" if error else ""
        raise _failure(engine, f"the reply held no result list{detail}")
    return _results(engine, address, records)


def _read_document(engine: Engine, address: str, text: str, content_type: str) -> list[SearchResult]:
    payload = text.encode("utf-8")
    try:
        if engine.reply == "xml":
            document = etree.fromstring(
                payload, etree.XMLParser(encoding="utf-8", resolve_entities=False, no_network=True)
            )
            for element in document.iter(etree.Element):
                element.tag = etree.QName(element).localname
        else:
            document = lxml_html.document_fromstring(payload, parser=lxml_html.HTMLParser(encoding="utf-8"))
    except etree.LxmlError as exc:
        raise _failure(engine, f"the reply was {content_type or 'untyped'} that could not be parsed") from exc

    if engine.blocked and document.xpath(engine.blocked):
        raise _failure(engine, "the reply was a bot check, not results")

    records: list[object] = [_record(item) for item in document.xpath(engine.items)]
    results = _results(engine, address, records)
    if results or (engine.empty and document.xpath(engine.empty)):
        return results

    page_title = " ".join(str(document.xpath("string(//title)")).split())
    kind = "feed" if engine.reply == "xml" else "page"
    described = f"a {kind} titled '{page_title}'" if page_title else f"an untitled {kind}"
    raise _failure(engine, f"the reply was {described} with no results to read")


def _record(item: object) -> object:
    if not isinstance(item, str):
        return item
    try:
        record: object = json.loads(item)
    except ValueError:
        return {}
    return record


def _results(engine: Engine, address: str, records: Sequence[object]) -> list[SearchResult]:
    results: list[SearchResult] = []
    for record in records:
        try:
            title = _plain(engine, _first(record, engine.title))
            url = _address(engine, address, record)
            if not title or not url:
                continue
            parts = (_plain(engine, _value(record, spec)) for spec in engine.snippet)
            results.append(
                SearchResult(
                    title=title,
                    url=url,
                    snippet=" | ".join(part for part in parts if part),
                    date=_date(_first(record, engine.date)),
                )
            )
        except (ValueError, etree.LxmlError):
            continue
    if records and not results:
        raise _failure(engine, f"none of the {len(records)} entries in the reply had a title and an address")
    return results


def _first(record: object, specs: tuple[str, ...]) -> str:
    return next((value for spec in specs if (value := _value(record, spec))), "")


def _value(record: object, spec: str, *, encode: bool = False) -> str:
    if isinstance(record, etree._Element):
        found: object = record.xpath(spec)
        if isinstance(found, list):
            found = found[0] if found else ""
        if isinstance(found, etree._Element):
            found = found.xpath("string()")
        return " ".join(str(found).split())

    encode = encode and _PLACEHOLDER.fullmatch(spec) is None
    values = {name: " ".join(_render(_dig(record, name)).split()) for name in _PLACEHOLDER.findall(spec)}
    if not all(values.values()):
        return ""

    def fill(match: re.Match[str]) -> str:
        value = values[match.group(1)]
        return quote(value, safe="/:,()'") if encode else value

    return _PLACEHOLDER.sub(fill, spec).strip()


def _dig(value: object, path: str) -> object:
    for part in path.split("."):
        if isinstance(value, dict):
            value = value.get(part)
        elif isinstance(value, list) and part.isdigit() and int(part) < len(value):
            value = value[int(part)]
        else:
            return None
    return value


def _render(value: object) -> str:
    if value is None or isinstance(value, bool | dict):
        return ""
    if isinstance(value, list):
        if all(isinstance(item, int) for item in value):
            return "-".join(f"{item:02d}" for item in value)
        return ", ".join(text for item in value if (text := _render(item)))
    return str(value)


def _plain(engine: Engine, text: str) -> str:
    if not engine.markup or not text:
        return text
    source = html.unescape(text) if engine.markup == "escaped" else text
    fragment = lxml_html.fragment_fromstring(_BLOCK_TAG.sub(" <", source), create_parent="div")
    return " ".join(str(fragment.xpath("string()")).split())


def _address(engine: Engine, request_address: str, record: object) -> str:
    link = next((value for spec in engine.url if (value := _value(record, spec, encode=True))), "")
    if not link:
        return ""
    address = urljoin(request_address, link)
    if engine.unwrap and (wrapped := re.search(engine.unwrap, address)):
        address = urljoin(request_address, unquote(wrapped.group(1)))
    parts = urlsplit(address)
    return address if parts.scheme in ("http", "https") and parts.netloc else ""


def _date(text: str) -> str:
    if _EPOCH.fullmatch(text):
        return datetime.fromtimestamp(int(text), tz=UTC).date().isoformat()
    if _ISO_TIMESTAMP.match(text):
        return text[:10]
    return text.rstrip(" ·")
