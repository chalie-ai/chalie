<script setup lang="ts">
import * as maplibregl from 'maplibre-gl';
import maplibreglWorkerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?url';
import 'maplibre-gl/dist/maplibre-gl.css';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { useMenu } from '../../composables/useMenu';

export interface RoutePayload {
  by: 'walk' | 'cycle' | 'drive';
  distance_m: number;
  minutes: number;
  total_minutes?: number;
  line: { type: 'LineString'; coordinates: [number, number][] };
  stops: {
    name: string;
    lat: number;
    lon: number;
    distance_m?: number;
    minutes?: number;
  }[];
}

type RouteStop = RoutePayload['stops'][number];

const props = defineProps<{ payload: RoutePayload }>();

const MODES: Record<RoutePayload['by'], { word: string; apple: string; google: string }> = {
  walk: { word: 'walking', apple: 'walking', google: 'walking' },
  cycle: { word: 'cycling', apple: 'cycling', google: 'bicycling' },
  drive: { word: 'driving', apple: 'driving', google: 'driving' },
};

const MAX_WAYPOINTS = 9;

const ROUTE_PADDING = 40;
const CREDIT_CLEARANCE = 20;
const PIN_SIZE = 24;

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
  const travel = `${formatDistance(distanceM)} · ${formatMinutes(minutes)} ${MODES[by].word}`;
  const total = props.payload.total_minutes;
  return total != null && total > minutes ? `${travel} · ${formatMinutes(total)} total` : travel;
});

function legLabel(stop: RouteStop): string {
  if (stop.minutes == null) return 'start';
  if (stop.minutes === 0 && (stop.distance_m ?? 0) > 0) return '<1 min';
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
  appleParams.set('mode', MODES[props.payload.by].apple);
  const links: MapLink[] = [
    { name: 'Apple Maps', url: `https://maps.apple.com/directions?${appleParams.toString()}` },
  ];
  if (waypoints.length <= MAX_WAYPOINTS) {
    const googleParams = new URLSearchParams({
      api: '1',
      origin: coordinates(stops[0]),
      destination: coordinates(stops[stops.length - 1]),
      travelmode: MODES[props.payload.by].google,
    });
    if (waypoints.length > 0) googleParams.set('waypoints', waypoints.map(coordinates).join('|'));
    links.push({ name: 'Google Maps', url: `https://www.google.com/maps/dir/?${googleParams.toString()}` });
  }
  return links;
});

const { wrapRef, triggerRef, menuRef, menuOpen, closeMenu, focusFirstItem, onMenuKeydown } = useMenu();

async function toggleMenu(): Promise<void> {
  menuOpen.value = !menuOpen.value;
  await focusFirstItem();
}

const mapEl = ref<HTMLDivElement | null>(null);
const mapFailed = ref(false);
let map: maplibregl.Map | null = null;
let creditObserver: ResizeObserver | null = null;

function failMap(error: unknown): void {
  console.error(error);
  mapFailed.value = true;
}

function pinkColor(): string {
  return getComputedStyle(document.documentElement).getPropertyValue('--pink').trim();
}

function routeBounds(): maplibregl.LngLatBounds {
  const points: Array<[number, number]> = [
    ...props.payload.line.coordinates,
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

function markerElement(index: number): HTMLElement {
  const el = document.createElement('div');
  el.className = 'route-card__pin';
  el.textContent = String(index + 1);
  return el;
}

function pinPosition(anchor: maplibregl.Point, placed: maplibregl.Point[], width: number, height: number): maplibregl.Point {
  const margin = PIN_SIZE / 2;
  const spacingSquared = (PIN_SIZE + 2) ** 2;
  const collision = (point: maplibregl.Point) => placed.find((other) => point.distSqr(other) < spacingSquared);
  if (!collision(anchor)) return anchor;
  let nearest = anchor;
  let distance = Infinity;

  function checkColumn(x: number): void {
    if (x < margin || x > width - margin) return;
    for (const direction of [-1, 1]) {
      const point = new maplibregl.Point(x, Math.max(margin, Math.min(anchor.y, height - margin)));
      while (point.y >= margin && point.y <= height - margin && point.dist(anchor) < distance) {
        const blocker = collision(point);
        if (!blocker) {
          nearest = point;
          distance = point.dist(anchor);
          break;
        }
        const reach = Math.sqrt(spacingSquared - (x - blocker.x) ** 2);
        point.y = blocker.y + direction * Math.ceil(reach);
      }
    }
  }

  checkColumn(anchor.x);
  for (let dx = 1; dx <= width && dx < distance; dx++) {
    checkColumn(anchor.x - dx);
    checkColumn(anchor.x + dx);
  }
  return nearest;
}

function drawStops(view: maplibregl.Map): void {
  const markers = props.payload.stops.map((stop, index) =>
    new maplibregl.Marker({ element: markerElement(index) }).setLngLat([stop.lon, stop.lat]).addTo(view),
  );
  const container = view.getContainer();
  const credit = container.querySelector<HTMLElement>('.maplibregl-ctrl-attrib');
  if (credit) {
    creditObserver = new ResizeObserver(() => fitRoute(credit));
    creditObserver.observe(credit);
    creditObserver.observe(container);
  }

  function layout(): void {
    const width = container.clientWidth;
    const placed: maplibregl.Point[] = [];
    const height = container.clientHeight - (credit?.offsetHeight ?? 0);
    for (const marker of markers) {
      const anchor = view.project(marker.getLngLat()).round();
      const visible = anchor.x >= 0 && anchor.x <= width && anchor.y >= 0 && anchor.y <= height;
      const point = visible ? pinPosition(anchor, placed, width, height) : anchor;
      if (visible) placed.push(point);
      const offset = point.sub(anchor);
      if (offset.equals(marker.getOffset())) continue;
      marker.setOffset(offset);
      const covered = placed.some((other) => other.dist(anchor) <= PIN_SIZE / 2);
      const style = marker.getElement().style;
      style.setProperty('--leader', `${covered ? 0 : Math.max(0, offset.mag() - PIN_SIZE / 2)}px`);
      style.setProperty('--angle', `${offset.angle() + Math.PI}rad`);
    }
  }
  view.on('move', layout);
  layout();
}

function drawRouteLine(): void {
  if (!map) return;
  map.addSource('route', {
    type: 'geojson',
    data: {
      type: 'Feature',
      properties: {},
      geometry: props.payload.line,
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
      cooperativeGestures: true,
      attributionControl: {
        compact: false,
        customAttribution:
          '<a href="https://www.openstreetmap.org/fixthemap" target="_blank" rel="noopener noreferrer">Fix the map</a>',
      },
    });
  } catch (err) {
    failMap(err);
    return;
  }
  drawStops(map);
  map.on('error', failMap);
  map.on('style.load', () => {
    map?.off('error', failMap);
    drawRouteLine();
  });
});

onBeforeUnmount(() => {
  creditObserver?.disconnect();
  map?.remove();
  map = null;
});
</script>

<template>
  <div class="rich-card route-card" :style="{ '--pin-size': `${PIN_SIZE}px` }">
    <div v-show="!mapFailed" ref="mapEl" class="route-card__map" />

    <div class="route-card__summary">
      <b>{{ stopsLabel }}</b>
      <span class="route-card__meta">{{ metaLabel }}</span>
    </div>

    <ol class="route-card__stops">
      <li v-for="(stop, index) in payload.stops" :key="index" class="route-card__stop">
        <span class="route-card__pin">{{ index + 1 }}</span>
        <span class="route-card__name">{{ stop.name }}</span>
        <span class="route-card__leg">{{ legLabel(stop) }}</span>
      </li>
    </ol>

    <div ref="wrapRef" class="route-card__open" @keydown="onMenuKeydown">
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
  width: var(--pin-size);
  height: var(--pin-size);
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

.route-card__map {
  width: 100%;
  aspect-ratio: 3 / 2;

  :deep(.route-card__pin) {
    @include route-pin;

    &::before {
      content: '';
      position: absolute;
      left: 50%;
      top: calc(50% - 1px);
      width: var(--leader, 0);
      height: 2px;
      background: var(--on-pink);
      transform-origin: left center;
      transform: rotate(var(--angle, 0rad)) translateX(calc(var(--pin-size) / 2));
    }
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
