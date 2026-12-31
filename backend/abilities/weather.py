import logging
import time
from datetime import datetime, timedelta, timezone
from typing import TYPE_CHECKING, ClassVar, cast
from urllib.parse import quote

import requests

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.weather_params_bag import WeatherParamsBag
from services.locale_service import format_date, get_timezone_name
from services.telemetry_service import TelemetryService
from services.time_utils import utc_now
from configs.enums.ability_category import AbilityCategory

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)

_WMO = {
    0: "Clear sky",
    1: "Mainly clear", 2: "Partly cloudy", 3: "Overcast",
    45: "Fog", 48: "Rime fog",
    51: "Light drizzle", 53: "Moderate drizzle", 55: "Dense drizzle",
    61: "Slight rain", 63: "Moderate rain", 65: "Heavy rain",
    71: "Slight snow", 73: "Moderate snow", 75: "Heavy snow",
    77: "Snow grains",
    80: "Slight showers", 81: "Moderate showers", 82: "Violent showers",
    85: "Slight snow showers", 86: "Heavy snow showers",
    95: "Thunderstorm", 96: "Thunderstorm with hail", 99: "Thunderstorm with heavy hail",
}

_RAIN_WORDS = ("rain", "drizzle", "shower")
_CLEAR_WORDS = ("clear", "sunny", "mainly clear")

_OPEN_METEO_BASE = "https://api.open-meteo.com"
_WTTR_BASE = "https://wttr.in"


class WeatherAbility(Ability[WeatherParamsBag]):
    PARAMS: ClassVar[type[ParamBag] | None] = WeatherParamsBag
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("forecast", "weather forecast", "temperature")
    NAME: ClassVar[str] = "weather"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.INFORMATION
    CARD_SHOWS_TEXT: ClassVar[bool] = True
    CARD_INSTRUCTION: ClassVar[str] = (
        "You MUST present this result by wrapping your synthesis in "
        "<span id='{tag}'>your synthesis here</span>. The span renders as a card; "
        "without it the user sees only plain text."
    )

    def get_summary(self) -> str:
        return "Get current weather and tomorrow's forecast for a city or device coordinates."

    def get_examples(self) -> list[str]:
        return [
            "what's the weather like today",
            "will it rain tomorrow",
            "do I need a jacket",
            "is it sunny outside",
            "temperature in London",
            "weather forecast for tomorrow",
            "should I bring an umbrella",
        ]

    def get_search_tooltip(self) -> str:
        return "weather forecasts"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.location: {
                "type": "string",
                "description": (
                    "City or place name (e.g. 'Malta', 'London'). Omit to "
                    "use the user's current location automatically."
                ),
            },
        },
        "required": [],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    _cache: ClassVar[dict[str, tuple[dict[str, object], float]]] = {}
    _CACHE_TTL: ClassVar[int] = 600

    def run(self, params: WeatherParamsBag) -> ToolResult:
        location_param = params.location
        mp = cast("MessageProcessor", self.mp)
        user_id = mp.config.user_id
        zone_name = get_timezone_name(user_id)
        lat, lon, location_name = _extract_location(user_id)

        if not location_param and (lat is None or lon is None):
            return ToolResult.err(
                "No location available: no device coordinates and no location parameter.",
                code="missing-location",
                hint="name a city, e.g. location=London",
            )

        cache_key = _build_cache_key(location_param, lat, lon, location_name, zone_name)

        cached = _get_fresh_cache(cache_key)
        if cached is not None:
            return ToolResult.ok(cached, rich=cached)

        result, open_meteo_err, wttr_err = _fetch_with_fallback(location_param, lat, lon, location_name, zone_name, user_id, cache_key)

        if result is not None:
            WeatherAbility._cache[cache_key] = (result, time.time())
            return ToolResult.ok(result, rich=result)

        payload = _stale_or_error(cache_key, open_meteo_err, wttr_err)
        if "error" in payload:
            return ToolResult.err(
                cast(str, payload["error"]),
                code="provider-unreachable",
                hint="try again shortly or name a specific city.",
                details=cast(str, payload.get("details", "")),
            )
        return ToolResult.ok(payload, rich=payload, stale=True)

    @classmethod
    def enrich_rich_payload(cls, payload: dict[str, object], user_id: int) -> dict[str, object]:
        """Invoked by rich_media_parser.enrich_payload when a card is serialized."""
        return {**payload, "time_zone": get_timezone_name(user_id)}


def _extract_location(user_id: int) -> tuple[float | None, float | None, str | None]:
    telemetry = TelemetryService.read(user_id)
    location = telemetry.location or {}
    lat = location.get("lat")
    lon = location.get("lon")
    return (
        lat if isinstance(lat, (int, float)) else None,
        lon if isinstance(lon, (int, float)) else None,
        telemetry.location_name,
    )


def _build_cache_key(location_param: str, lat: float | None, lon: float | None, location_name: str | None, zone_name: str) -> str:
    if location_name and not location_param:
        base = location_name.lower()
    elif lat is not None and lon is not None and not location_param:
        base = f"{lat:.4f},{lon:.4f}"
    else:
        base = location_param.lower() if location_param else "auto"
    return f"{base}|{zone_name}"


def _get_fresh_cache(cache_key: str) -> dict[str, object] | None:
    if cache_key not in WeatherAbility._cache:
        return None
    cached_result, cached_ts = WeatherAbility._cache[cache_key]
    if (time.time() - cached_ts) < WeatherAbility._CACHE_TTL:
        return cached_result
    return None


def _fetch_with_fallback(location_param: str, lat: float | None, lon: float | None, location_name: str | None, zone_name: str, user_id: int, cache_key: str) -> tuple[dict[str, object] | None, str, str]:
    result = None
    open_meteo_err = ""
    wttr_err = ""
    have_coords = lat is not None and lon is not None
    use_telemetry_coords = have_coords and (not location_param or _matches_telemetry(location_param, location_name))

    if use_telemetry_coords:
        result, open_meteo_err = _fetch_open_meteo(cast(float, lat), cast(float, lon), location_name or f"{cast(float, lat):.4f}, {cast(float, lon):.4f}", zone_name)

    if result is None and location_param:
        result, wttr_err = _fetch_wttr(location_param, user_id)
        if result is not None and use_telemetry_coords and location_name:
            result["location"] = location_name

    if result is None:
        logger.warning(f"[WEATHER] Both sources failed, retrying with 5s timeout for '{cache_key}'")
        if use_telemetry_coords:
            result, _ = _fetch_open_meteo(cast(float, lat), cast(float, lon), location_name or f"{cast(float, lat):.4f}, {cast(float, lon):.4f}", zone_name, timeout=5)
        if result is None and location_param:
            result, _ = _fetch_wttr(location_param, user_id, timeout=5)
            if result is not None and use_telemetry_coords and location_name:
                result["location"] = location_name

    return result, open_meteo_err, wttr_err


def _matches_telemetry(location_param: str, location_name: str | None) -> bool:
    if not location_param or not location_name:
        return False
    p = location_param.strip().lower()
    n = location_name.strip().lower()
    return p in n or n in p


def _stale_or_error(cache_key: str, open_meteo_err: str, wttr_err: str) -> dict[str, object]:
    if cache_key in WeatherAbility._cache:
        logger.warning(f"[WEATHER] All sources unavailable, returning stale cache for '{cache_key}'")
        return WeatherAbility._cache[cache_key][0]

    failures = []
    if open_meteo_err:
        failures.append(f"Open-Meteo: {open_meteo_err}")
    if wttr_err:
        failures.append(f"wttr.in: {wttr_err}")
    logger.error(f"[WEATHER] All weather sources unavailable for '{cache_key}': {'; '.join(failures)}")
    return {
        "error": "All weather sources unavailable",
        "details": "; ".join(failures) if failures else "Unknown error",
    }


def _fetch_open_meteo(lat: float, lon: float, location_name: str, zone_name: str, timeout: int = 15) -> tuple[dict[str, object] | None, str]:
    try:
        url = (
            f"{_OPEN_METEO_BASE}/v1/forecast"
            f"?latitude={lat}&longitude={lon}"
            "&current=temperature_2m,apparent_temperature,relative_humidity_2m,"
            "precipitation,weather_code,wind_speed_10m,wind_direction_10m,is_day"
            "&hourly=temperature_2m,weather_code"
            "&daily=weathercode,precipitation_probability_max,precipitation_sum,"
            "temperature_2m_max,temperature_2m_min,sunrise,sunset"
            "&wind_speed_unit=kmh"
            f"&timezone={quote(zone_name, safe='')}"
            "&forecast_days=2"
        )
        resp = requests.get(url, timeout=timeout, headers={"User-Agent": "Chalie/1.0 cognitive-agent"})
        resp.raise_for_status()
        data = resp.json()

        cc = data.get("current")
        if not cc:
            return None, "No current data in response"

        weather_code = int(cc.get("weather_code", 0))
        condition = _WMO.get(weather_code, f"Code {weather_code}")
        condition_lower = condition.lower()

        temp_c = float(cc.get("temperature_2m", 0))
        feels_like_c = float(cc.get("apparent_temperature", temp_c))

        daily = data.get("daily", {})
        tomorrow_condition = None
        tomorrow_precip_chance = None
        tomorrow_precip_mm = None
        tomorrow_max_c = None
        tomorrow_min_c = None
        sunrise = None
        sunset = None
        if daily and len(daily.get("time", [])) > 1:
            raw_code = daily.get("weathercode", [None, None])[1]
            if raw_code is not None:
                tomorrow_condition = _WMO.get(int(raw_code), f"Code {raw_code}")
            tomorrow_precip_chance = daily.get("precipitation_probability_max", [None, None])[1]
            tomorrow_precip_mm = daily.get("precipitation_sum", [None, None])[1]
            tomorrow_max_c = daily.get("temperature_2m_max", [None, None])[1]
            tomorrow_min_c = daily.get("temperature_2m_min", [None, None])[1]
            sunrise_arr = daily.get("sunrise", [])
            sunset_arr = daily.get("sunset", [])
            sunrise = sunrise_arr[0] if sunrise_arr else None
            sunset = sunset_arr[0] if sunset_arr else None

        hourly_strip = _extract_hourly_strip(data.get("hourly", {}), cc.get("time", ""))

        return {
            "location": location_name,
            "condition": condition,
            "temperature_c": temp_c,
            "temperature_f": round(temp_c * 9 / 5 + 32, 1),
            "feels_like_c": feels_like_c,
            "humidity_pct": int(cc.get("relative_humidity_2m", 0)),
            "wind_kmh": float(cc.get("wind_speed_10m", 0)),
            "wind_direction": _degrees_to_compass(float(cc.get("wind_direction_10m", 0))),
            "visibility_km": None,
            "uv_index": None,
            "precip_mm": float(cc.get("precipitation", 0)),
            "observation_time": cc.get("time", ""),
            "is_raining": any(w in condition_lower for w in _RAIN_WORDS),
            "is_daylight": bool(cc.get("is_day", 1)),
            "is_hot": feels_like_c >= 30,
            "is_cold": feels_like_c <= 10,
            "is_windy": float(cc.get("wind_speed_10m", 0)) >= 30,
            "is_clear": weather_code in (0, 1),
            "forecast_tomorrow_condition": tomorrow_condition,
            "forecast_tomorrow_max_c": tomorrow_max_c,
            "forecast_tomorrow_min_c": tomorrow_min_c,
            "forecast_tomorrow_precip_chance_pct": tomorrow_precip_chance,
            "forecast_tomorrow_precip_mm": tomorrow_precip_mm,
            "sunrise": sunrise,
            "sunset": sunset,
            "hourly": hourly_strip,
        }, ""
    except (requests.RequestException, ValueError, KeyError, IndexError, TypeError) as e:
        logger.warning(f"[WEATHER] Open-Meteo failed for ({lat},{lon}): {e}")
        return None, str(e)


def _fetch_wttr(location: str, user_id: int, timeout: int = 15) -> tuple[dict[str, object] | None, str]:
    try:
        url = f"{_WTTR_BASE}/{location}?format=j1"
        resp = requests.get(url, timeout=timeout, headers={"User-Agent": "Chalie/1.0 cognitive-agent"})
        resp.raise_for_status()
        resp.encoding = "utf-8"
        data = resp.json()

        current_conditions = data.get("current_condition")
        if not current_conditions or not isinstance(current_conditions, list):
            return None, "No current_condition in response"
        cc = current_conditions[0]
        if not cc or not isinstance(cc, dict):
            return None, "Invalid current_condition format"

        nearest = data.get("nearest_area", [])
        if nearest and isinstance(nearest, list):
            area = nearest[0]
            area_name = (area.get("areaName") or [{}])[0].get("value", location)
            country = (area.get("country") or [{}])[0].get("value", "")
            location_name = f"{area_name}, {country}" if country else area_name
        else:
            location_name = location

        condition = (cc.get("weatherDesc") or [{}])[0].get("value", "")
        condition_lower = condition.lower()
        temp_c = float(cc.get("temp_C", 0))
        feels_like_c = float(cc.get("FeelsLikeC", temp_c))
        obs_time = cc.get("localObsDateTime", "")

        weather_days = data.get("weather", [])
        tomorrow_condition = None
        tomorrow_precip_chance = None
        tomorrow_precip_mm = None
        tomorrow_max_c = None
        tomorrow_min_c = None
        if len(weather_days) > 1:
            tmrw = weather_days[1]
            tmrw_hourly = tmrw.get("hourly", [])
            if tmrw_hourly:
                tomorrow_precip_chance = max(int(h.get("chanceofrain", 0)) for h in tmrw_hourly)
                tomorrow_precip_mm = round(sum(float(h.get("precipMM", 0)) for h in tmrw_hourly), 1)
                noon = tmrw_hourly[4] if len(tmrw_hourly) > 4 else tmrw_hourly[-1]
                tomorrow_condition = (noon.get("weatherDesc") or [{}])[0].get("value", "") or None
            tomorrow_max_c = float(tmrw.get("maxTempC", 0)) if tmrw.get("maxTempC") is not None else None
            tomorrow_min_c = float(tmrw.get("minTempC", 0)) if tmrw.get("minTempC") is not None else None

        payload: dict[str, object] = {
            "location": location_name,
            "condition": condition,
            "temperature_c": temp_c,
            "temperature_f": float(cc.get("temp_F", 0)),
            "feels_like_c": feels_like_c,
            "humidity_pct": int(cc.get("humidity", 0)),
            "wind_kmh": float(cc.get("windspeedKmph", 0)),
            "wind_direction": cc.get("winddir16Point", ""),
            "visibility_km": float(cc.get("visibility", 0)),
            "uv_index": int(cc.get("uvIndex", 0)),
            "precip_mm": float(cc.get("precipMM", 0)),
            "observation_time": _account_observation_time(cc.get("observation_time"), user_id),
            "is_raining": any(w in condition_lower for w in _RAIN_WORDS),
            "is_hot": feels_like_c >= 30,
            "is_cold": feels_like_c <= 10,
            "is_windy": float(cc.get("windspeedKmph", 0)) >= 30,
            "is_clear": any(w in condition_lower for w in _CLEAR_WORDS),
            "forecast_tomorrow_condition": tomorrow_condition,
            "forecast_tomorrow_max_c": tomorrow_max_c,
            "forecast_tomorrow_min_c": tomorrow_min_c,
            "forecast_tomorrow_precip_chance_pct": tomorrow_precip_chance,
            "forecast_tomorrow_precip_mm": tomorrow_precip_mm,
            "sunrise": None,
            "sunset": None,
            "hourly": [],
        }
        daylight = _estimate_daylight(obs_time)
        if daylight is not None:
            payload["is_daylight"] = daylight
        return payload, ""
    except (requests.RequestException, ValueError, KeyError, IndexError, TypeError) as e:
        logger.warning(f"[WEATHER] wttr.in failed for '{location}': {e}")
        return None, str(e)


def _account_observation_time(raw_value: object, user_id: int) -> str:
    if not isinstance(raw_value, str):
        return ""
    try:
        parsed = datetime.strptime(raw_value, "%I:%M %p")
    except ValueError:
        return ""
    now_utc = utc_now()
    combined = parsed.replace(
        year=now_utc.year, month=now_utc.month, day=now_utc.day, tzinfo=timezone.utc
    )
    if combined - now_utc > timedelta(hours=1):
        combined -= timedelta(days=1)
    return format_date(combined, user_id) or ""


def _extract_hourly_strip(hourly: dict[str, object], current_iso: str) -> list[dict[str, object]]:
    if not hourly:
        return []
    times = cast(list[object], hourly.get("time", []))
    temps = cast(list[object], hourly.get("temperature_2m", []))
    codes = cast(list[object], hourly.get("weather_code", []))
    if not times or not temps:
        return []

    start_idx = 0
    if current_iso:
        prefix = current_iso[:13]
        for i, t in enumerate(times):
            if cast(str, t).startswith(prefix):
                start_idx = i
                break

    out: list[dict[str, object]] = []
    end_idx = min(start_idx + 8, len(times))
    for i in range(start_idx, end_idx):
        try:
            hour: int | None = int(cast(str, times[i])[11:13])
        except (ValueError, IndexError):
            hour = None
        try:
            temp: int | None = round(float(cast(float, temps[i])))
        except (TypeError, ValueError, IndexError):
            temp = None
        code: int | None = None
        if i < len(codes):
            try:
                code = int(cast(int, codes[i]))
            except (TypeError, ValueError):
                code = None
        if hour is not None and temp is not None:
            out.append({"hour": hour, "temp_c": temp, "code": code})
    return out


def _degrees_to_compass(degrees: float) -> str:
    directions = ["N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE",
                  "S", "SSW", "SW", "WSW", "W", "WNW", "NW", "NNW"]
    return directions[round(degrees / 22.5) % 16]


def _estimate_daylight(obs_time: str) -> bool | None:
    try:
        if obs_time:
            parts = obs_time.strip().split(" ")
            if len(parts) >= 2:
                hour = int(parts[1].split(":")[0])
                if len(parts) >= 3:
                    if parts[2].upper() == "PM" and hour != 12:
                        hour += 12
                    elif parts[2].upper() == "AM" and hour == 12:
                        hour = 0
                return 6 <= hour <= 20
    except (ValueError, IndexError):
        pass
    return None
