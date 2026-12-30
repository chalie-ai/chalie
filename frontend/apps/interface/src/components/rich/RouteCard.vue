<script setup lang="ts">
import * as maplibregl from 'maplibre-gl';
import maplibreglWorkerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?url';
import 'maplibre-gl/dist/maplibre-gl.css';
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue';
import { renderMarkup } from '../../composables/useMarkup';

export interface RoutePayload {
  by: 'walk' | 'cycle' | 'drive';
  distance_m: number;
  minutes: number;
  line: string;
  stops: {
    name: string;
    found?: string;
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

const ROUTE_PADDING = 40;
const CREDIT_CLEARANCE = 20;

function decodePolyline(line: string): Array<[number, number]> {
  let index = 0;
  const readVarint = (): number => {
    let shift = 0;
    let result = 0;
    let byte = 0;
    do {
      byte = (line.codePointAt(index++) ?? 63) - 63;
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
  const parts = stop.name.split(',');
  const first = parts[0]?.trim() ?? '';
  const second = parts[1]?.trim() ?? '';
  return second && /^\d[0-9A-Za-z/-]*$/.test(first) ? `${first} ${second}` : first;
}

function legLabel(stop: RouteStop, index: number): string {
  if (index === 0) return 'start';
  if (stop.minutes == null) return '';
  return formatMinutes(stop.minutes);
}

function coordinates(stop: RouteStop): string {
  return `${stop.lat},${stop.lon}`;
}

interface MapLink { name: string; url: string }

const mapLinks = computed<MapLink[]>(() => {
  const stops = props.payload.stops;
  const waypoints = stops.slice(1, -1);
  const appleParams = new URLSearchParams();
  appleParams.set('source', coordinates(stops[0]));
  for (const stop of waypoints) appleParams.append('waypoint', coordinates(stop));
  appleParams.set('destination', coordinates(stops[stops.length - 1]));
  appleParams.set('mode', MODE_WORDS[props.payload.by]);
  const links: MapLink[] = [
    { name: 'Apple Maps', url: `https://maps.apple.com/directions?${appleParams.toString()}` },
  ];
  if (waypoints.length <= MAX_WAYPOINTS) {
    const googleParams = new URLSearchParams({
      api: '1',
      origin: coordinates(stops[0]),
      destination: coordinates(stops[stops.length - 1]),
      travelmode: GOOGLE_MODES[props.payload.by],
    });
    if (waypoints.length > 0) googleParams.set('waypoints', waypoints.map(coordinates).join('|'));
    links.push({ name: 'Google Maps', url: `https://www.google.com/maps/dir/?${googleParams.toString()}` });
  }
  return links;
});

const wrapRef = ref<HTMLElement | null>(null);
const triggerRef = ref<HTMLButtonElement | null>(null);
const menuRef = ref<HTMLElement | null>(null);
const menuOpen = ref(false);

function closeMenu(): void {
  menuOpen.value = false;
}

async function toggleMenu(): Promise<void> {
  menuOpen.value = !menuOpen.value;
  await focusFirstItem();
}

async function focusFirstItem(): Promise<void> {
  await nextTick();
  menuRef.value?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
}

function onMenuKeydown(e: KeyboardEvent): void {
  if (e.key === 'Escape') {
    e.stopPropagation();
    closeMenu();
    triggerRef.value?.focus();
    return;
  }
  if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
  e.preventDefault();
  const items = Array.from(menuRef.value?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []);
  const at = items.indexOf(document.activeElement as HTMLElement);
  const step = e.key === 'ArrowDown' ? 1 : -1;
  items[(at + step + items.length) % items.length]?.focus();
}

function onDocumentClick(e: MouseEvent): void {
  const wrap = wrapRef.value;
  if (menuOpen.value && !(wrap && e.composedPath().includes(wrap))) closeMenu();
}

const mapEl = ref<HTMLDivElement | null>(null);
const mapFailed = ref(false);
let map: maplibregl.Map | null = null;
let creditObserver: ResizeObserver | null = null;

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

function fitRoute(credit: HTMLElement): void {
  if (!map) return;
  map.resize();
  map.fitBounds(routeBounds(), {
    padding: {
      top: ROUTE_PADDING,
      left: ROUTE_PADDING,
      right: ROUTE_PADDING,
      bottom: credit.offsetHeight + CREDIT_CLEARANCE,
    },
    duration: 0,
  });
}

function keepRouteClearOfCredit(el: HTMLElement): void {
  const credit = el.querySelector<HTMLElement>('.maplibregl-ctrl-attrib');
  if (!credit) return;
  creditObserver = new ResizeObserver(() => fitRoute(credit));
  creditObserver.observe(credit);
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
  document.addEventListener('click', onDocumentClick);
  const el = mapEl.value;
  if (!el) return;
  try {
    map = new maplibregl.Map({
      container: el,
      style: 'https://tiles.openfreemap.org/styles/liberty',
      bounds: routeBounds(),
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
  keepRouteClearOfCredit(el);
  drawStops();
  map.on('style.load', drawRouteLine);
});

onBeforeUnmount(() => {
  document.removeEventListener('click', onDocumentClick);
  creditObserver?.disconnect();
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

    <div ref="wrapRef" class="route-card__open">
      <button
        ref="triggerRef"
        type="button"
        class="route-card__open-button"
        aria-haspopup="menu"
        :aria-expanded="menuOpen"
        @click.stop="toggleMenu"
      >Open in…</button>
      <div
        v-if="menuOpen"
        ref="menuRef"
        class="menu-panel route-card__menu"
        role="menu"
        aria-label="Open in"
        @keydown="onMenuKeydown"
      >
        <a
          v-for="link in mapLinks"
          :key="link.name"
          class="menu-item"
          role="menuitem"
          :href="link.url"
          target="_blank"
          rel="noopener noreferrer"
          @click="closeMenu"
        >{{ link.name }}</a>
      </div>
    </div>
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

.route-card__open {
  position: relative;
  margin: 0 22px 18px;
}

.route-card__open-button {
  display: block;
  width: 100%;
  padding: 13px 0;
  text-align: center;
  border: none;
  border-radius: var(--radius);
  background: var(--pink);
  color: var(--on-pink);
  font-family: var(--font-ui);
  font-size: var(--fs-body);
  font-weight: 600;
  cursor: pointer;
}

.route-card__menu {
  position: absolute;
  bottom: calc(100% + 6px);
  left: 0;
  right: 0;
  z-index: 200;
}

.route-card__menu .menu-item {
  text-decoration: none;
}
</style>
