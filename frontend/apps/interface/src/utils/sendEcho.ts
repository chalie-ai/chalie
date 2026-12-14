import { createVNode, render } from 'vue';
import type { ConversationAttachment, ConversationMessage } from '../api/conversation';
import UserBubble from '../components/conversation/UserBubble.vue';
import { onTurnLanded, resolveScopeContainer } from './turnDom';

interface MountedEcho {
  host: HTMLElement;
}

const _echoes = new Map<string, MountedEcho>();

function scopeKey(threadId: number, type: string): string {
  return `${type}:${threadId}`;
}

export const ECHO_ROW_STYLE = [
  'width: 100%',
  'max-width: var(--dock-width)',
  'margin: var(--read-gap-lg, 30px) auto 0',
].join('; ');

let _registered = false;
function _ensureRegistered(): void {
  if (_registered) return;
  _registered = true;
  onTurnLanded((turnId, landedType) => clearSendEcho(turnId, landedType));
}

function echoAttachments(files: File[]): ConversationAttachment[] {
  return files.map((file) => ({
    filename: file.name,
    mime_type: file.type,
    is_image: file.type.startsWith('image/'),
    url: '',
  }));
}

export function mountSendEcho(
  text: string,
  threadId: number,
  type: string,
  files: File[] = [],
): void {
  _ensureRegistered();
  const container = resolveScopeContainer(threadId, type);
  if (!container) return;

  const key = scopeKey(threadId, type);
  clearSendEcho(threadId, type);

  const host = document.createElement('div');
  host.dataset.sendEcho = key;
  host.style.cssText = ECHO_ROW_STYLE;
  container.appendChild(host);

  const message: ConversationMessage = {
    id: `echo-${key}`,
    role: 'user',
    content: text,
    timestamp: new Date().toISOString(),
    created_at: new Date().toISOString(),
    attachments: echoAttachments(files),
  };
  render(createVNode(UserBubble, { message }), host);

  _echoes.set(key, { host });
}

export function clearSendEcho(threadId: number, type: string): void {
  const key = scopeKey(threadId, type);
  const echo = _echoes.get(key);
  if (!echo) return;
  render(null, echo.host);
  echo.host.remove();
  _echoes.delete(key);
}
