import type { ConversationMessage, ToolCallChip } from '../api/conversation';
import type { LiveToolPill } from './liveActTrail';
import { VISION_IMAGE_FIELD, VISION_KEY, isVideoPath } from './toolCatalog';

export interface VisionCall {
  id: string;
  image: string;
  video: boolean;
  failed: boolean;
}

export function visionImageSrc(id: string): string {
  return `/api/tool-calls/image/${id}`;
}

export function imageBasename(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

function imageParam(params: Record<string, unknown> | null): string {
  const image = params?.[VISION_IMAGE_FIELD];
  return typeof image === 'string' ? image : '';
}

function fromChip(chip: ToolCallChip): VisionCall | null {
  if (chip.tool_name !== VISION_KEY) return null;
  const image = imageParam(chip.params);
  return image ? { id: String(chip.id), image, video: isVideoPath(image), failed: chip.state === 'error' } : null;
}

function fromPill(pill: LiveToolPill): VisionCall | null {
  if (pill.name !== VISION_KEY) return null;
  const image = imageParam(pill.params);
  return image ? { id: pill.id, image, video: isVideoPath(image), failed: pill.resolved && !pill.ok } : null;
}

export function visionCallsByMessage(
  messages: readonly ConversationMessage[],
  pills: readonly LiveToolPill[],
): Map<string, VisionCall[]> {
  const live = new Map<string, VisionCall>();
  for (const pill of pills) {
    const call = fromPill(pill);
    if (call) live.set(call.id, call);
  }

  const groups = new Map<string, VisionCall[]>();
  const seen = new Set<string>();
  let rowId: string | null = null;

  const add = (call: VisionCall | null): void => {
    if (!call || rowId === null || seen.has(call.id)) return;
    seen.add(call.id);
    const group = groups.get(rowId);
    if (group) group.push(call);
    else groups.set(rowId, [call]);
  };

  for (const message of messages) {
    if (message.role === 'user') rowId = message.id;
    for (const chip of message.tool_calls ?? []) add(live.get(String(chip.id)) ?? fromChip(chip));
  }
  for (const call of live.values()) add(call);
  return groups;
}
