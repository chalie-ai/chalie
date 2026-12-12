import type { ConversationMessage } from '../api/conversation';
import { extractText } from '../composables/useMarkup';

export function messagePlaintext(msg: ConversationMessage): string {
  if (msg.segments?.length) {
    return extractText(msg.segments.map((s) => s.content ?? s.synthesis ?? '').join(' '));
  }
  return extractText(msg.content ?? '');
}

export function turnSpeechText(messages: ConversationMessage[]): string {
  return messages
    .filter((m) => m.role === 'assistant' && !!(m.content || m.segments?.length))
    .map(messagePlaintext)
    .filter(Boolean)
    .join(' ');
}
