<script setup lang="ts">
import * as maplibregl from 'maplibre-gl';
import maplibreglWorkerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?url';
import 'maplibre-gl/dist/maplibre-gl.css';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { renderMarkup } from '../../composables/useMarkup';

export interface RoutePayload {
  by: 'walk' | 'cycle' | 'drive';
  distance_m: number;
  minutes: number;
  line: string;
  stops: {
    name: string;
    found?: string;
    city?: string;
    lat: number;
    lon: number;
    distance_m?: number;
    minutes?: number;
  }[];
}

type RouteStop = RoutePayload['stops'][number];

const props = defineProps<{ payload: RoutePayload; synthesis?: string }>();

const MODE_WORDS: Record<RoutePayload['by'], string> = {
  walk: 'walking',
  cycle: 'cycling',
  drive: 'driving',
};

const GOOGLE_MODES: Record<RoutePayload['by'], string> = {
  walk: 'walking',
  cycle: 'bicycling',
  drive: 'driving',
};

const MAX_WAYPOINTS = 9;

function decodePolyline(line: string): Array<[number, number]> {
  let index = 0;
  const readVarint = (): number => {
    let shift = 0;
    let result = 0;
    let byte = 0;
    do {
      byte = line.charCodeAt(index++) - 63;
      result |= (byte & 0x1f) << shift;
      shift += 5;
    } while (byte >= 0x20);
    return result & 1 ? ~(result >> 1) : result >> 1;
  };
  let lat = 0;
  let lon = 0;
  const coords: Array<[number, number]> = [];
  while (index < line.length) {
    lat += readVarint();
    lon += readVarint();
    coords.push([lon / 1e5, lat / 1e5]);
  }
  return coords;
}

const decodedLine = decodePolyline(props.payload.line);

function formatDistance(meters: number): string {
  if (meters < 1000) return `${Math.round(meters)} m`;
  return `${Math.round(meters / 100) / 10} km`;
}

function formatMinutes(minutes: number): string {
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (rest === 0) return `${hours} h`;
  return `${hours} h ${rest} min`;
}

const stopsLabel = computed<string>(() => `${props.payload.stops.length} stops`);

const metaLabel = computed<string>(() => {
  const { distance_m: distanceM, minutes, by } = props.payload;
  return `${formatDistance(distanceM)} · ${formatMinutes(minutes)} ${MODE_WORDS[by]}`;
});

const captionHtml = computed<string>(() => (props.synthesis ? renderMarkup(props.synthesis) : ''));

function stopTitle(stop: RouteStop): string {
  return stop.name.split(',')[0].trim();
}

function legLabel(stop: RouteStop, index: number): string {
  if (index === 0) return 'start';
  if (stop.minutes == null) return '';
  return formatMinutes(stop.minutes);
}

function stopQuery(stop: RouteStop): string {
  const city = stop.city;
  if (!city) return `${stop.lat},${stop.lon}`;
  if (stop.name.includes(city)) return stop.name;
  return `${stop.name}, ${city}`;
}

const mapsUrl = computed<string | null>(() => {
  const stops = props.payload.stops;
  const waypoints = stops.slice(1, -1);
  if (waypoints.length > MAX_WAYPOINTS) return null;
  const params = new URLSearchParams({
    api: '1',
    origin: stopQuery(stops[0]),
    destination: stopQuery(stops[stops.length - 1]),
    travelmode: GOOGLE_MODES[props.payload.by],
  });
  if (waypoints.length > 0) params.set('waypoints', waypoints.map(stopQuery).join('|'));
  return `https://www.google.com/maps/dir/?${params.toString()}`;
});

const mapEl = ref<HTMLDivElement | null>(null);
const mapFailed = ref(false);
let map: maplibregl.Map | null = null;

function pinkColor(): string {
  return getComputedStyle(document.documentElement).getPropertyValue('--pink').trim();
}

function routeBounds(): maplibregl.LngLatBounds {
  const points: Array<[number, number]> = [
    ...decodedLine,
    ...props.payload.stops.map((stop) => [stop.lon, stop.lat] as [number, number]),
  ];
  const bounds = new maplibregl.LngLatBounds();
  for (const point of points) bounds.extend(point);
  return bounds;
}

function markerElement(index: number): HTMLElement {
  const el = document.createElement('div');
  el.className = 'route-card__pin';
  el.textContent = String(index + 1);
  return el;
}

function drawStops(): void {
  if (!map) return;
  for (const [index, stop] of props.payload.stops.entries()) {
    new maplibregl.Marker({ element: markerElement(index) }).setLngLat([stop.lon, stop.lat]).addTo(map);
  }
}

function drawRouteLine(): void {
  if (!map) return;
  map.addSource('route', {
    type: 'geojson',
    data: {
      type: 'Feature',
      properties: {},
      geometry: { type: 'LineString', coordinates: decodedLine },
    },
  });
  const lineLayer: Extract<maplibregl.AddLayerObject, { type: 'line' }> = {
    id: 'route-line',
    type: 'line',
    source: 'route',
    paint: {
      'line-color': pinkColor(),
      'line-width': 5,
    },
    layout: {
      'line-cap': 'round',
      'line-join': 'round',
    },
  };
  map.addLayer(lineLayer);
}

maplibregl.setWorkerUrl(maplibreglWorkerUrl);

onMounted(() => {
  const el = mapEl.value;
  if (!el) return;
  try {
    map = new maplibregl.Map({
      container: el,
      style: 'https://tiles.openfreemap.org/styles/liberty',
      bounds: routeBounds(),
      fitBoundsOptions: { padding: 40 },
      cooperativeGestures: true,
      attributionControl: {
        compact: false,
        customAttribution:
          '<a href="https://www.openstreetmap.org/fixthemap" target="_blank" rel="noopener noreferrer">Fix the map</a>',
      },
    });
  } catch (err) {
    console.error(err);
    mapFailed.value = true;
    return;
  }
  drawStops();
  map.on('style.load', drawRouteLine);
});

onBeforeUnmount(() => {
  map?.remove();
  map = null;
});
</script>

<template>
  <div class="rich-card route-card">
    <div v-if="synthesis" class="route-card__caption" v-html="captionHtml" />

    <div v-show="!mapFailed" ref="mapEl" class="route-card__map" />

    <div class="route-card__summary">
      <b>{{ stopsLabel }}</b>
      <span class="route-card__meta">{{ metaLabel }}</span>
    </div>

    <ol class="route-card__stops">
      <li v-for="(stop, index) in payload.stops" :key="index" class="route-card__stop">
        <span class="route-card__pin">{{ index + 1 }}</span>
        <span class="route-card__name">{{ stopTitle(stop) }}</span>
        <span class="route-card__leg">{{ legLabel(stop, index) }}</span>
      </li>
    </ol>

    <a
      v-if="mapsUrl"
      class="route-card__maps"
      :href="mapsUrl"
      target="_blank"
      rel="noopener noreferrer"
    >Open in Google Maps</a>
  </div>
</template>

<style scoped lang="scss">
@mixin route-pin {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  border-radius: 50%;
  background: var(--pink);
  color: var(--on-pink);
  border: 2px solid var(--on-pink);
  font-family: var(--font-ui);
  font-size: 0.75rem;
  font-weight: 700;
  line-height: 1;
}

.rich-card.route-card {
  padding: 0;
  overflow: hidden;
  width: 100%;
  max-width: 100%;
  margin-bottom: var(--space-md);
}

.route-card__caption {
  padding: 16px 22px 0;
  font-size: var(--fs-body);
  line-height: 1.55;
  color: var(--text);
}

.route-card__map {
  width: 100%;
  aspect-ratio: 3 / 2;
  margin-top: 12px;

  :deep(.route-card__pin) {
    @include route-pin;
  }

  :deep(.maplibregl-ctrl-attrib) {
    color: rgba(0, 0, 0, 0.75);
  }
}

.route-card__summary {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 22px 4px;
  font-size: var(--fs-body);
  color: var(--text);
}

.route-card__meta {
  color: var(--muted);
}

.route-card__stops {
  list-style: none;
  margin: 0;
  padding: 8px 22px 12px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.route-card__stop {
  display: flex;
  align-items: center;
  gap: 10px;
}

.route-card__pin {
  @include route-pin;
  flex: none;
}

.route-card__name {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
  font-size: var(--fs-body);
  color: var(--text);
}

.route-card__leg {
  flex: none;
  color: var(--muted);
  font-size: var(--fs-mono);
  font-variant-numeric: tabular-nums;
}

.route-card__maps {
  display: block;
  margin: 0 22px 18px;
  padding: 13px 0;
  text-align: center;
  border-radius: var(--radius);
  background: var(--pink);
  color: var(--on-pink);
  font-family: var(--font-ui);
  font-size: var(--fs-body);
  font-weight: 600;
  text-decoration: none;
}
</style>
