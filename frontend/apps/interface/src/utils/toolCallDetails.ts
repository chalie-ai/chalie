import { reactive } from 'vue';
import { conversation, type ToolCallDetail } from '../api/conversation';
import type { StepCall } from './turnSteps';

type CallRef = Pick<StepCall, 'id' | 'state'> & { subagentRunning?: boolean };

const openRows = reactive(new Set<number>());

const details = new Map<number, ToolCallDetail>();

const reads = new Map<number, { state: StepCall['state']; ended: boolean; read: Promise<ToolCallDetail> }>();

export function detailOpen(id: number): boolean {
  return openRows.has(id);
}

export function toggleDetail(id: number): void {
  if (openRows.has(id)) openRows.delete(id);
  else openRows.add(id);
}

export function lastDetail(id: number): ToolCallDetail | undefined {
  return details.get(id);
}

export function readDetail(call: CallRef): Promise<ToolCallDetail> {
  const ended = call.subagentRunning === false;
  const cached = details.get(call.id);
  if (cached?.state === call.state && !(ended && cached.delegate?.working)) return Promise.resolve(cached);
  const pending = reads.get(call.id);
  if (pending?.state === call.state && (pending.ended || !ended)) return pending.read;
  return rereadDetail(call);
}

export function rereadDetail(call: CallRef): Promise<ToolCallDetail> {
  const read = conversation.toolCall(call.id);
  reads.set(call.id, { state: call.state, ended: call.subagentRunning === false, read });
  const settle = (detail?: ToolCallDetail): void => {
    if (reads.get(call.id)?.read !== read) return;
    reads.delete(call.id);
    if (detail) details.set(call.id, detail);
  };
  read.then(settle, () => settle());
  return read;
}
