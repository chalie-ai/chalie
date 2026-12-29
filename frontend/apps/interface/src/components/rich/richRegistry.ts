import type { Component } from 'vue';
import { defineAsyncComponent } from 'vue';
import type { ConversationSegment } from '../../api/conversation';

export interface RichCardEntry {
  component: Component;
}

const loaders: Record<string, () => Promise<{ default: Component }>> = {
  weather: () => import('./WeatherCard.vue'),
  route: () => import('./RouteCard.vue'),
  schedule: () => import('./SchedulerCard.vue'),
  list: () => import('./ListCard.vue'),
  timer: () => import('./TimerCard.vue'),
  calendar: () => import('./CalendarCard.vue'),
  contacts: () => import('./ContactsCard.vue'),
  image_preview: () => import('./ImagePreviewCard.vue'),
  artifact_share: () => import('./ArtifactShareCard.vue'),
};

const asyncCards: Record<string, Component> = Object.fromEntries(
  Object.entries(loaders).map(([base, load]) => [base, defineAsyncComponent(load)]),
);

const loadedCards = new Map<string, Component>();

function baseOf(tag: string): string {
  return tag.replace(/_\d+$/, '');
}

export async function preloadRichCards(segments: ConversationSegment[]): Promise<void> {
  const bases = new Set(
    segments
      .filter((seg) => seg.type === 'rich')
      .map((seg) => baseOf(seg.tag ?? ''))
      .filter((base) => base in loaders && !loadedCards.has(base)),
  );
  await Promise.allSettled(
    [...bases].map(async (base) => {
      loadedCards.set(base, (await loaders[base]()).default);
    }),
  );
}

export function resolveRichCard(tag: string): RichCardEntry | undefined {
  const base = baseOf(tag);
  const component = loadedCards.get(base) ?? asyncCards[base];
  return component ? { component } : undefined;
}
