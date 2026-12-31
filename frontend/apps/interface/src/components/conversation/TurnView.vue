<script setup lang="ts">
import { computed, onBeforeUnmount } from 'vue';
import { ConfigType, LoadingSkeleton, useAsksStore } from '@chalie/shared';
import type { InlineAsk } from '@chalie/shared';
import type { ConversationMessage } from '../../api/conversation';
import { liveTrailsFor } from '../../utils/liveActTrail';
import { openedPages } from '../../utils/openedPages';
import { criticChecking, criticReviews, didWork, hasReply, mergeWork, showsWork } from '../../utils/turnSteps';
import { visionCallsByMessage } from '../../utils/visionCalls';
import UserBubble from './UserBubble.vue';
import ChalieBubble from './ChalieBubble.vue';
import ActivityLine from './ActivityLine.vue';
import BubbleFooter from './BubbleFooter.vue';
import SourcesCard from './SourcesCard.vue';
import type { CompactionNote } from '../../stores/compaction';
import { usePendingStore } from '../../stores/pending';
import { useTurnsStore } from '../../stores/turns';

const props = withDefaults(
  defineProps<{
    turnId: number;
    threadId: number;
    type?: string;
    channel?: string | null;
    live?: boolean;
    crashed?: boolean;
    stopped?: boolean;
    notes?: CompactionNote[];
  }>(),
  { type: ConfigType.USER, channel: null, live: false, crashed: false, stopped: false, notes: () => [] },
);

const channel = computed(() => props.channel);

const turns = useTurnsStore();
turns.show(props.turnId, props.channel ?? props.type);
onBeforeUnmount(() => turns.hide(props.turnId));

const turn = computed(() => turns.byId[props.turnId] ?? null);
const messages = computed<ConversationMessage[]>(() => turn.value?.messages ?? []);

const repliesLate = computed(() => channel.value == null && props.type === ConfigType.USER);

const asks = useAsksStore();

const pending = usePendingStore();

const pendingAsk = computed<InlineAsk | null>(() =>
  channel.value == null
    ? (asks.inline.find(
        (a) => a.data.origin?.thread_id === props.threadId && a.data.origin.type === props.type,
      ) ?? null)
    : null,
);

const liveLine = computed(() => ({
  pills: props.live ? liveTrailsFor(channel.value ?? props.type, props.threadId).flatMap((t) => t.pills) : [],
  ask: pendingAsk.value,
  repliesLate: repliesLate.value,
}));

const visionByMessage = computed(() => visionCallsByMessage(messages.value, liveLine.value.pills));

interface ActivityRow {
  kind: 'activity';
  key: string;
  message: ConversationMessage | null;
}

interface MsgRow {
  kind: 'msg';
  key: string;
  message: ConversationMessage;
}

interface FooterRow {
  kind: 'footer';
  key: string;
  message: ConversationMessage;
  durationMs: number | null;
}

interface SourcesRow {
  kind: 'sources';
  key: string;
  pages: string[];
}

interface NoteRow {
  kind: 'note';
  key: string;
  tokensSaved: number;
}

type DisplayRow = MsgRow | ActivityRow | FooterRow | SourcesRow | NoteRow;

function rowMessageId(row: DisplayRow): number | null {
  return (row.kind === 'msg' || row.kind === 'footer' || row.kind === 'activity') && row.message
    ? Number(row.message.id)
    : null;
}

function lastRowAtOrBefore(rows: DisplayRow[], afterId: number): number {
  for (let i = rows.length - 1; i >= 0; i--) {
    const id = rowMessageId(rows[i]);
    if (id != null && id <= afterId) return i;
  }
  return -1;
}

function savedThousands(tokens: number): string {
  return tokens >= 10_000 ? String(Math.round(tokens / 1000)) : String(Math.round(tokens / 100) / 10);
}

const droppedOnCancel = computed<Set<string>>(() => {
  const ids = new Set<string>();
  if (!props.live || pending.laneFor(props.type, props.threadId).length) return ids;
  const list = messages.value;
  for (let i = list.length - 1; i >= 0; i--) {
    const message = list[i];
    if (message.role !== 'user' || message.joined) break;
    ids.add(message.id);
  }
  return ids;
});

const displayRows = computed<DisplayRow[]>(() => {
  const rows: DisplayRow[] = [];

  const liveIds = new Set(liveLine.value.pills.map((p) => p.id));
  const activity: ActivityRow = { kind: 'activity', key: 'activity', message: null };

  let body: DisplayRow[] = [];
  let settled = false;
  let last: { at: number; footer: FooterRow } | undefined;
  let lastText: typeof last;
  let start = '';
  let worked = false;
  let run: { at: number; row: MsgRow | ActivityRow; steps: ConversationMessage[] } | undefined;
  const pages = new Set<string>();

  const closingRows = (footer: FooterRow): DisplayRow[] =>
    pages.size ? [{ kind: 'sources', key: `sources-${footer.message.id}`, pages: [...pages] }, footer] : [footer];

  const flush = (open: boolean): void => {
    const closing = lastText ?? last;
    if (!settled && !open && closing) body.splice(closing.at, 0, ...closingRows(closing.footer));
    rows.push(...body);
  };

  for (const stored of messages.value) {
    const calls = stored.tool_calls ?? [];
    const kept = calls.filter((c) => !liveIds.has(String(c.id)));
    const message = kept.length === calls.length ? stored : { ...stored, tool_calls: kept };
    const own: MsgRow = { kind: 'msg', key: `msg-${message.id}`, message };
    start ||= message.created_at;
    if (message.role === 'user') {
      run = undefined;
      if (message.joined) {
        body.push(own);
      } else {
        flush(false);
        rows.push(own);
        body = [];
        settled = worked = false;
        last = lastText = undefined;
        start = message.created_at;
        pages.clear();
      }
      continue;
    }
    for (const url of openedPages(calls)) pages.add(url);
    const live = !activity.message && (kept.length < calls.length || (props.live && criticChecking(kept)));
    const work = live || didWork(message);
    const reply = hasReply(message);
    if (reply) {
      run = undefined;
      if (live) activity.message = message;
      body.push(live ? activity : own);
    } else {
      const steps = [...(run?.steps ?? []), message];
      const merged = { ...steps[0], ...mergeWork(steps) };
      if (live || showsWork(merged) || criticReviews(merged.tool_calls).length) {
        const row = live || run?.row === activity ? activity : (run?.row ?? own);
        row.message = merged;
        if (run) body[run.at] = row;
        else body.push(row);
        run = { at: run?.at ?? body.length - 1, row, steps };
      }
    }
    worked ||= work;
    const durationMs = worked ? Date.parse(message.created_at) - Date.parse(start) : null;
    const footer: FooterRow = { kind: 'footer', key: `footer-${message.id}`, message, durationMs };
    last = { at: body.length, footer };
    if (reply) lastText = last;
    if (message.settled) {
      body.push(...closingRows(footer));
      pages.clear();
      run = undefined;
      settled = true;
      worked = false;
      start = '';
    }
  }

  if (props.live && !activity.message) {
    if (run) {
      activity.message = run.row.message;
      body[run.at] = activity;
    } else {
      body.push(activity);
    }
  }
  flush(props.live);
  return rows;
});

type RowRole = 'user' | 'chalie' | 'note';

interface RowEntry {
  role: RowRole;
  isLead: boolean;
  row: DisplayRow;
}

const notedRows = computed<DisplayRow[]>(() => {
  if (channel.value != null) return displayRows.value;
  const rows = [...displayRows.value];
  props.notes.forEach((note, i) => {
    const at = note.afterId == null ? rows.length : lastRowAtOrBefore(rows, note.afterId) + 1;
    rows.splice(at, 0, { kind: 'note', key: `note-${i}`, tokensSaved: note.tokensSaved });
  });
  return rows;
});

const rowEntries = computed<RowEntry[]>(() => {
  let prevRole: RowRole | null = null;
  return notedRows.value.map((row) => {
    let role: RowRole = row.kind === 'msg' && row.message.role === 'user' ? 'user' : 'chalie';
    if (row.kind === 'note') role = 'note';
    const isLead = role !== prevRole;
    prevRole = role;
    return { role, isLead, row };
  });
});

const showCrashNote = computed<boolean>(() =>
  props.crashed
  && !displayRows.value.some((r) => r.kind === 'msg' && r.message.role === 'assistant' && r.message.content.trim() !== ''),
);

</script>

<template>
  <div class="turn-view" :data-turn-id="turnId">
    <LoadingSkeleton v-if="!turn && !turns.failed[turnId]" class="turn-view__loading" :rows="3" label="Loading turn" />
    <div v-else-if="!turn" class="msg-row msg-row--chalie msg-row--lead">
      <p class="turn-crashed">This turn could not be loaded.</p>
    </div>
    <div
      v-for="ar in rowEntries"
      :key="ar.row.key"
      class="msg-row"
      :class="[`msg-row--${ar.role}`, ar.isLead ? 'msg-row--lead' : 'msg-row--cont', `msg-row--${ar.row.kind}`]"
    >
      <p v-if="ar.row.kind === 'note'" class="turn-compacted">
        Compacted thread - saved {{ savedThousands((ar.row as NoteRow).tokensSaved) }}k tokens
      </p>

      <BubbleFooter
        v-else-if="ar.row.kind === 'footer'"
        :message="(ar.row as FooterRow).message"
        :duration-ms="(ar.row as FooterRow).durationMs"
      />

      <SourcesCard v-else-if="ar.row.kind === 'sources'" :pages="(ar.row as SourcesRow).pages" />

      <UserBubble
        v-else-if="ar.role === 'user'"
        :message="(ar.row as MsgRow).message"
        :vision-calls="visionByMessage.get((ar.row as MsgRow).message.id) ?? []"
        :label="(ar.row as MsgRow).message.speaker ?? (channel ? 'Task from Chalie' : null)"
        :collapsible="channel == null && (ar.row as MsgRow).message.reply_from != null"
        :data-dropped-on-cancel="droppedOnCancel.has((ar.row as MsgRow).message.id) || undefined"
      />

      <ChalieBubble v-else :message="(ar.row as MsgRow | ActivityRow).message" :replies-late="repliesLate">
        <template v-if="ar.row.kind === 'activity'" #step>
          <ActivityLine v-bind="liveLine" :work="(ar.row as ActivityRow).message" />
        </template>
      </ChalieBubble>
    </div>

    <div v-if="showCrashNote" class="msg-row msg-row--chalie msg-row--lead">
      <p class="turn-crashed">This turn ended unexpectedly.</p>
    </div>
    <div v-if="stopped" class="msg-row msg-row--chalie msg-row--lead">
      <p class="turn-stopped">This subagent was stopped.</p>
    </div>
  </div>
</template>

<style scoped lang="scss">
.turn-view {
  display: flex;
  flex-direction: column;
}

.turn-view__loading {
  max-width: var(--dock-width);
  margin: var(--read-gap-lg, 30px) auto 0;
}

.msg-row {
  display: flex;
  width: 100%;
  max-width: var(--dock-width);
  margin-inline: auto;
}

.msg-row--user {
  justify-content: flex-end;
}

.msg-row--note {
  justify-content: center;
}

.msg-row--lead {
  margin-top: var(--read-gap-lg, 30px);
}
.msg-row--cont {
  margin-top: var(--read-gap-xs, 6px);
}

.msg-row--chalie.msg-row--cont:not(.msg-row--footer) {
  margin-top: var(--read-gap, var(--space-lg));
}

.turn-compacted {
  margin: 0;
  font-size: var(--fs-mono);
  color: var(--muted);
}

.turn-crashed,
.turn-stopped {
  margin: 0;
  font-size: var(--fs-body);
  font-style: italic;
  color: var(--muted);
}
</style>
