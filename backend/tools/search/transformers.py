import gzip
import html
import json
import logging
import re
import xml.etree.ElementTree as ET
from datetime import datetime, timezone
from typing import cast
from urllib.parse import quote

from services.locale_service import format_date

logger = logging.getLogger(__name__)


FIELD_MAPS = {
    'wikipedia': {
        'results_path': 'query.search',
        'title': 'title',
        'snippet': 'snippet',
        'url_template': 'https://en.wikipedia.org/wiki/{title}',
    },
    'wikidata': {
        'results_path': 'search',
        'title': 'label',
        'snippet': 'description',
        'url': 'concepturi',
    },
    'github': {
        'results_path': 'items',
        'title': 'full_name',
        'snippet': 'description',
        'url': 'html_url',
        'date': 'updated_at',
    },
    'hn_algolia': {
        'results_path': 'hits',
        'title': 'title',
        'snippet': 'story_text|comment_text',
        'url': 'url|story_url',
        'date': 'created_at',
        'url_fallback_template': 'https://news.ycombinator.com/item?id={objectID}',
    },
    'reddit': {
        'results_path': 'data.children',
        'unwrap_key': 'data',
        'title': 'title',
        'snippet': 'selftext',
        'url': 'url',
        'date': 'created_utc',
        'url_fallback_template': 'https://www.reddit.com{permalink}',
    },
    'stack_exchange': {
        'results_path': 'items',
        'title': 'title',
        'snippet': 'tags',
        'url': 'link',
        'date': 'creation_date',
    },
    'open_library': {
        'results_path': 'docs',
        'title': 'title',
        'snippet': 'author_name',
        'url_template': 'https://openlibrary.org{key}',
        'date': 'first_publish_year',
    },
    'musicbrainz': {
        'results_path': 'recordings',
        'title': 'title',
        'snippet': '_artist_credit',
        'url_template': 'https://musicbrainz.org/recording/{id}',
    },
    'itunes': {
        'results_path': 'results',
        'title': 'trackName|collectionName',
        'snippet': 'shortDescription|longDescription|artistName',
        'url': 'trackViewUrl|collectionViewUrl',
        'date': 'releaseDate',
    },
    'nominatim': {
        'results_path': '',
        'title': 'display_name',
        'snippet': 'type',
        'url_template': 'https://www.openstreetmap.org/?mlat={lat}&mlon={lon}#map=15/{lat}/{lon}',
    },
}


_TITLE_CAP = 200

_SUMMARY_CAP = 300


def _cap_text(text: str, cap: int) -> str:
    if len(text) <= cap:
        return text
    return text[: cap - 1] + "…"


def transform(provider_name: str, response_format: str, raw_data: object, user_id: int, limit: int = 5) -> list[dict[str, object]]:
    try:
        if response_format == 'atom_xml':
            return _transform_atom(provider_name, raw_data, user_id, limit)
        elif response_format == 'rss_xml':
            return _transform_rss(provider_name, raw_data, user_id, limit)
        elif response_format == 'json_gzip':
            if isinstance(raw_data, bytes):
                return _transform_json_gzip(provider_name, raw_data, user_id, limit)
            return _transform_json(provider_name, cast("dict[str, object]", raw_data), user_id, limit)
        else:
            return _transform_json(provider_name, cast("dict[str, object]", raw_data), user_id, limit)
    except Exception as e:
        logger.warning(f'[SEARCH] transform failed for {provider_name}: {e}')
        return []


def cap_result_fields(
    items: list[dict[str, object]],
    title_cap: int = _TITLE_CAP,
    summary_cap: int = _SUMMARY_CAP,
) -> list[dict[str, object]]:
    capped_items: list[dict[str, object]] = []
    for item in items:
        capped = dict(item)
        title = item.get("title")
        if isinstance(title, str):
            capped["title"] = _cap_text(title, title_cap)
        summary = item.get("summary")
        if isinstance(summary, str):
            capped["summary"] = _cap_text(summary, summary_cap)
        capped_items.append(capped)
    return capped_items


def _transform_json(provider_name: str, data: dict[str, object], user_id: int, limit: int) -> list[dict[str, object]]:
    field_map = FIELD_MAPS.get(provider_name)
    if not field_map:
        logger.warning(f'[SEARCH] No field map for provider: {provider_name}')
        return []

    items = _resolve_path(data, field_map.get('results_path', ''))
    if not isinstance(items, list):
        return []

    results: list[dict[str, object]] = []
    for item in items[:limit]:
        unwrap = field_map.get('unwrap_key')
        if unwrap and isinstance(item, dict):
            item = item.get(unwrap, item)
        item = cast("dict[str, object]", item)

        fm: dict[str, object] = cast("dict[str, object]", field_map)
        title = _extract_field(item, field_map.get('title', ''))
        snippet = _extract_snippet(item, field_map.get('snippet', ''))
        url = _extract_url(item, fm)
        date = _extract_date(item, field_map.get('date', ''), user_id)

        if not title and not snippet:
            continue

        results.append({
            'title': _clean_html(title or ''),
            'snippet': _clean_html(snippet or ''),
            'url': url or '',
            'provider': provider_name,
            'date': date,
        })

    return results


_ATOM_NS = {'atom': 'http://www.w3.org/2005/Atom'}


def _transform_atom(provider_name: str, raw_data: object, user_id: int, limit: int) -> list[dict[str, object]]:
    if isinstance(raw_data, bytes):
        raw_data = raw_data.decode('utf-8', errors='replace')

    root = ET.fromstring(cast("str", raw_data))
    entries = root.findall('atom:entry', _ATOM_NS)

    results: list[dict[str, object]] = []
    for entry in entries[:limit]:
        title = _xml_text(entry, 'atom:title', _ATOM_NS)
        summary = _xml_text(entry, 'atom:summary', _ATOM_NS)
        url = _xml_text(entry, 'atom:id', _ATOM_NS)
        published = _xml_text(entry, 'atom:published', _ATOM_NS)

        if not title:
            continue

        results.append({
            'title': _clean_whitespace(title),
            'snippet': _clean_whitespace(summary or ''),
            'url': url or '',
            'provider': provider_name,
            'date': _local_day(published, user_id) if published else None,
        })

    return results


def _transform_rss(provider_name: str, raw_data: object, user_id: int, limit: int) -> list[dict[str, object]]:
    if isinstance(raw_data, bytes):
        raw_data = raw_data.decode('utf-8', errors='replace')

    root = ET.fromstring(cast("str", raw_data))
    items = root.findall('.//item')

    results: list[dict[str, object]] = []
    for item in items[:limit]:
        title = _xml_text_plain(item, 'title')
        link = _xml_text_plain(item, 'link')
        pub_date = _xml_text_plain(item, 'pubDate')
        source_el = item.find('source')
        source = source_el.text if source_el is not None else None

        if not title:
            continue

        snippet = f'Source: {source}' if source else ''

        results.append({
            'title': title.strip(),
            'snippet': snippet,
            'url': link or '',
            'provider': provider_name,
            'date': _parse_rss_date(pub_date, user_id) if pub_date else None,
        })

    return results


def _transform_json_gzip(provider_name: str, raw_data: bytes, user_id: int, limit: int) -> list[dict[str, object]]:
    try:
        decompressed = gzip.decompress(raw_data)
        data = cast("dict[str, object]", json.loads(decompressed))
    except Exception as e:
        logger.warning(f'[SEARCH] gzip decompress failed for {provider_name}: {e}')
        return []

    return _transform_json(provider_name, data, user_id, limit)


def _resolve_path(data: object, path: str) -> object:
    if not path:
        return data
    for key in path.split('.'):
        if isinstance(data, dict):
            data = data.get(key)
        else:
            return None
    return data


def _extract_field(item: dict[str, object], field_spec: str) -> str:
    if not field_spec:
        return ''
    for field in field_spec.split('|'):
        field = field.strip()
        value = item.get(field)
        if value is not None:
            if isinstance(value, list):
                return ', '.join(str(v) for v in value[:5])
            return str(value)
    return ''


def _extract_snippet(item: dict[str, object], snippet_spec: str) -> str:
    if snippet_spec == '_artist_credit':
        credits = item.get('artist-credit', [])
        if credits:
            artists = [cast("dict[str, object]", c).get('name', '') for c in cast("list[object]", credits) if isinstance(c, dict)]
            return ', '.join(str(a) for a in artists if a)
        return ''

    return _extract_field(item, snippet_spec)


def _extract_url(item: dict[str, object], field_map: dict[str, object]) -> str:
    url_spec = field_map.get('url', '')
    if url_spec:
        url = _extract_field(item, cast("str", url_spec))
        if url:
            return url

    fallback = cast("str", field_map.get('url_fallback_template', ''))
    if fallback:
        try:
            return fallback.format(**item)
        except (KeyError, ValueError):
            pass

    template = cast("str", field_map.get('url_template', ''))
    if template:
        try:
            formatted = template.format(**{
                k: quote(str(v), safe='') if k == 'title' else str(v)
                for k, v in item.items()
                if v is not None
            })
            return formatted
        except (KeyError, ValueError):
            pass

    return ''



def _extract_date(item: dict[str, object], date_spec: str, user_id: int) -> str | None:
    if not date_spec:
        return None

    raw = _extract_field(item, date_spec)
    if not raw:
        return None

    try:
        ts = float(raw)
        if ts > 1_000_000_000:
            return format_date(datetime.fromtimestamp(ts, tz=timezone.utc), user_id, '%Y-%m-%d')
    except (ValueError, TypeError, OverflowError):
        pass

    if re.match(r'^\d{4}$', raw):
        return raw

    if len(raw) >= 10 and raw[4] == '-':
        return _local_day(raw, user_id)

    return None


def _local_day(raw: str, user_id: int) -> str:
    try:
        parsed = datetime.fromisoformat(raw)
    except ValueError:
        return raw[:10]
    if parsed.tzinfo is None:
        return raw[:10]
    return format_date(parsed, user_id, '%Y-%m-%d') or raw[:10]


_HTML_TAG_RE = re.compile(r'<[^>]+>')
_WHITESPACE_RE = re.compile(r'\s{2,}')


def _clean_html(text: str) -> str:
    text = _HTML_TAG_RE.sub('', text)
    text = html.unescape(text)
    return _WHITESPACE_RE.sub(' ', text).strip()


def _clean_whitespace(text: str) -> str:
    return _WHITESPACE_RE.sub(' ', text).strip()



def _xml_text(element: object, tag: str, namespaces: dict[str, str]) -> str | None:
    el = cast("ET.Element", element).find(tag, namespaces)
    return el.text.strip() if el is not None and el.text else None


def _xml_text_plain(element: object, tag: str) -> str | None:
    el = cast("ET.Element", element).find(tag)
    return el.text.strip() if el is not None and el.text else None


def _parse_rss_date(date_str: str, user_id: int) -> str | None:
    try:
        from email.utils import parsedate_to_datetime
        dt = parsedate_to_datetime(date_str)
        return format_date(dt, user_id, '%Y-%m-%d')
    except Exception:
        return None
