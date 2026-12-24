<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, ref, watch } from 'vue';
import { toggleItem } from '../../api/lists';

export interface ListData {
  skill?: 'list';
  id: string | number;
  name: string;
  items: Array<{ id: string | number; content: string; checked: boolean }>;
}

export interface ListPayload extends ListData {
  list?: ListData;
}

interface ListItem {
  id: string | number;
  content: string;
  checked: boolean;
  busy?: boolean;
  touched?: boolean;
}

const props = defineProps<{ payload: ListPayload }>();

const listData = computed<ListData>(() => props.payload.list ?? props.payload);

const items = ref<ListItem[]>([]);

watch(
  listData,
  (data) => {
    const touched = new Map(items.value.filter((i) => i.touched).map((i) => [i.id, i]));
    items.value = (data.items ?? []).map((i) => touched.get(i.id) ?? { ...i });
  },
  { immediate: true },
);

const doneCount = computed<number>(() => items.value.filter((i) => i.checked).length);

const progressPercent = computed<number>(() =>
  items.value.length ? (doneCount.value / items.value.length) * 100 : 0,
);

async function onToggle(item: ListItem): Promise<void> {
  if (item.busy) return;
  const newState = !item.checked;

  item.checked = newState;
  item.busy = true;
  item.touched = true;

  try {
    await toggleItem(listData.value.id, item.id, newState);
    item.busy = false;
  } catch {
    item.checked = !newState;
    item.busy = false;
  }
}
</script>

<template>
  <div class="rich-card list-card">
    <div class="list-card__head">
      <h4 class="list-card__title">{{ listData.name }}</h4>
      <div class="list-card__progress">
        <b>{{ doneCount }}</b> / {{ items.length }} done
      </div>
    </div>

    <div class="list-card__bar">
      <div class="list-card__bar-fill" :style="{ width: progressPercent + '%' }" />
    </div>

    <div class="list-card__items">
      <button
        v-for="(item, index) in items"
        :key="index"
        type="button"
        class="list-card__item"
        :class="{ 'list-card__item--done': item.checked }"
        :aria-pressed="item.checked"
        @click="onToggle(item)"
      >
        <span class="list-card__check" aria-hidden="true">
          <Icon name="check" />
        </span>
        <span class="list-card__text">{{ item.content }}</span>
      </button>
    </div>
  </div>
</template>

<style scoped lang="scss">
.list-card__head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  margin-bottom: 10px;
}

.list-card__title {
  font-size: var(--fs-title);
  font-weight: 500;
  letter-spacing: -0.005em;
  margin: 0;
  color: var(--text);
}

.list-card__progress {
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  color: var(--muted);
  letter-spacing: 0.06em;
}

.list-card__progress b {
  color: var(--allow-text);
  font-weight: 500;
}

.list-card__bar {
  height: 2px;
  background: var(--cell);
  overflow: hidden;
  margin-bottom: 6px;
}

.list-card__bar-fill {
  height: 100%;
  background: var(--pink);
}

.list-card__items {
  display: flex;
  flex-direction: column;
}

.list-card__item {
  display: grid;
  grid-template-columns: 22px 1fr;
  gap: 12px;
  align-items: flex-start;
  width: 100%;
  margin: 0;
  padding: 10px 0;
  background: none;
  text-align: left;

  &:hover {
    background: var(--surface-2);
  }
}

.list-card__check {
  width: 18px;
  height: 18px;
  border: 1.5px solid var(--control);
  background: transparent;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  margin-top: 1px;
  flex-shrink: 0;

  .icon {
    font-size: 11px;
    -webkit-text-stroke: 0.06em currentColor;
    opacity: 0;
    color: var(--on-pink);
  }
}

.list-card__item--done {
  .list-card__check {
    background: var(--pink);
    border-color: var(--pink);

    .icon {
      opacity: 1;
    }
  }

  .list-card__text {
    color: var(--muted);
    text-decoration: line-through;
  }
}

.list-card__text {
  min-width: 0;
  overflow-wrap: anywhere;
  font-size: var(--fs-body);
  color: var(--text);
  line-height: 1.4;
}
</style>
