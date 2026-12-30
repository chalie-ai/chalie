import { reactive } from 'vue';
import type { IconName, TurnExecutionState } from '@chalie/shared';
import type { ConversationMessage, ToolCallChip } from '../api/conversation';
import { delegateState } from './liveActTrail';
import { callKind, type CallKind } from './toolCatalog';

export type StepCall = Pick<ToolCallChip, 'id' | 'tool_name' | 'params' | 'summary' | 'state' | 'delegate'>;

export interface StepWork {
  id?: string;
  thinking?: ConversationMessage['thinking'];
  tool_calls?: StepCall[] | null;
}

const SUBAGENT_MARK: Record<TurnExecutionState, StepCall['state']> = {
  working: 'started',
  completed: 'done',
  crashed: 'error',
  cancelled: 'error',
};

export function callMark(call: StepCall, repliesLate: boolean): StepCall['state'] {
  return repliesLate && call.state === 'done' && call.delegate ? SUBAGENT_MARK[delegateState(call.delegate)] : call.state;
}

export function callLabel(call: StepCall): string {
  return call.summary.trim() || call.tool_name;
}

const THOUGHT_NAME = 'Thought';
const THOUGHT_ICON: IconName = 'sparkles';

export function thought(thinking: StepWork['thinking']): string {
  if (!thinking) return '';
  return thinking.duration_ms > 0 || thinking.count > 0 ? THOUGHT_NAME : '';
}

export interface StepHead {
  name: string;
  icon: IconName | null;
  word: string;
}

export function stepHead(label: string | null | undefined, live: boolean, unfoldable: boolean): StepHead | null {
  if (label) return { name: '', icon: null, word: label };
  if (!live && !unfoldable) return null;
  return { name: THOUGHT_NAME, icon: THOUGHT_ICON, word: live ? 'Thinking…' : '' };
}

export function didWork(work: StepWork): boolean {
  return Boolean(thought(work.thinking) || work.tool_calls?.length);
}

export function visibleCalls(calls: readonly StepCall[] | null | undefined): StepCall[] {
  return (calls ?? []).filter((c) => !callKind(c).hidden);
}

export const CRITIC_LIVE_LABEL = 'The critic is checking the work';

export const CRITIC_HEAD: StepHead = { name: '', icon: 'glasses', word: 'Critic review' };

function criticCalls(calls: readonly StepCall[] | null | undefined): StepCall[] {
  return (calls ?? []).filter((c) => c.tool_name === 'goal_critic');
}

export function finishedCritics(calls: readonly StepCall[] | null | undefined): StepCall[] {
  return criticCalls(calls).filter((c) => c.state !== 'started');
}

export function criticRunning(calls: readonly StepCall[] | null | undefined): boolean {
  return criticCalls(calls).some((c) => c.state === 'started');
}

export function hasReply(message: Pick<ConversationMessage, 'content' | 'segments'>): boolean {
  return Boolean(message.content?.trim()) || Boolean(message.segments?.some((s) => s.type === 'rich'));
}

export function showsWork(work: StepWork): boolean {
  return Boolean(thought(work.thinking) || visibleCalls(work.tool_calls).length);
}

export function mergeWork<C extends StepCall>(
  steps: readonly { thinking?: StepWork['thinking']; tool_calls?: readonly C[] | null }[],
): { thinking: StepWork['thinking']; tool_calls: C[] } {
  const thoughts = steps.flatMap((s) => (s.thinking ? [s.thinking] : []));
  const sum = (pick: (t: NonNullable<StepWork['thinking']>) => number): number =>
    thoughts.reduce((total, t) => total + pick(t), 0);
  return {
    thinking: thoughts.length ? { count: 0, duration_ms: sum((t) => t.duration_ms), tokens: sum((t) => t.tokens) } : null,
    tool_calls: steps.flatMap((s) => s.tool_calls ?? []),
  };
}

export interface CallsSummary {
  text: string;
  failed: number;
}

interface KindCount {
  kind: CallKind;
  targets: Set<string>;
  untargeted: number;
}

const LIST = new Intl.ListFormat('en-GB', { type: 'conjunction' });

export function summarizeCalls(shown: readonly StepCall[], repliesLate: boolean, live: boolean): CallsSummary {
  const counts = new Map<string, KindCount>();
  for (const call of shown) {
    const kind = callKind(call);
    const group = kind.group ?? kind.key;
    const count = counts.get(group) ?? { kind, targets: new Set<string>(), untargeted: 0 };
    counts.set(group, count);
    const targets = targetsOf(kind, call);
    targets.forEach((t) => count.targets.add(t));
    if (!targets.length) count.untargeted += 1;
  }
  const phrases = [...counts.values()].map((c) =>
    countPhrase((live && c.kind.running) || c.kind, c.targets.size + c.untargeted),
  );
  const listed = phrases.length > 3 ? [...phrases.slice(0, 3), `${phrases.length - 3} more`] : phrases;
  const text = LIST.format(listed);
  const failed = shown.filter((c) => callMark(c, repliesLate) === 'error').length;
  return { text: text.charAt(0).toUpperCase() + text.slice(1), failed };
}

function targetsOf(kind: CallKind, call: StepCall): string[] {
  const value = kind.target ? call.params?.[kind.target] : undefined;
  return [value].flat().filter((v) => v != null && v !== '').map((v) => JSON.stringify(v));
}

function countPhrase(phrases: Pick<CallKind, 'one' | 'many'>, n: number): string {
  return n === 1 ? phrases.one : phrases.many.replace('{n}', String(n));
}

const openCalls = reactive(new Set<number>());

export function callsOpen(calls: readonly StepCall[]): boolean {
  return calls.some((c) => openCalls.has(c.id));
}

export function setCallsOpen(calls: readonly StepCall[], open: boolean): void {
  for (const { id } of calls) {
    if (open) openCalls.add(id);
    else openCalls.delete(id);
  }
}
