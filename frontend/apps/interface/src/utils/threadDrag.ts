import { ref } from 'vue';
import type { ThreadBlock } from '../api/conversation';

export const THREAD_DND_MIME = 'application/x-chalie-thread';

export interface ThreadDragSource {
  turnId: number;
  type: string;
  projectId: number | null;
}

const _source = ref<ThreadDragSource | null>(null);
const _hoveredProjectId = ref<number | null | undefined>(undefined);
let _listening = false;

export function beginThreadDrag(block: ThreadBlock, type: string): void {
  _source.value = { turnId: block.thread_id, type, projectId: block.project_id ?? null };
  _hoveredProjectId.value = undefined;
  if (_listening) return;
  _listening = true;
  document.addEventListener('dragend', endThreadDrag);
  document.addEventListener('drop', endThreadDrag);
}

export function endThreadDrag(): void {
  if (_listening) {
    _listening = false;
    document.removeEventListener('dragend', endThreadDrag);
    document.removeEventListener('drop', endThreadDrag);
  }
  _source.value = null;
  _hoveredProjectId.value = undefined;
}

export function threadDragSource(): ThreadDragSource | null {
  return _source.value;
}

export function isThreadDrag(ev: DragEvent): boolean {
  return ev.dataTransfer?.types?.includes(THREAD_DND_MIME) === true;
}

export function hoveredDropProjectId(): number | null | undefined {
  return _hoveredProjectId.value;
}

export function setHoveredDropProjectId(projectId: number | null): void {
  _hoveredProjectId.value = projectId;
}

export function clearHoveredDropProjectId(): void {
  _hoveredProjectId.value = undefined;
}
