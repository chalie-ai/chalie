import type { IconName } from '@chalie/shared';

const DELEGATE_CHANNEL_PREFIX = 'delegate:';

export function isDelegateChannel(channel: unknown): channel is string {
  return typeof channel === 'string' && channel.startsWith(DELEGATE_CHANNEL_PREFIX);
}

export function delegateName(channel: string): string {
  return channel.slice(DELEGATE_CHANNEL_PREFIX.length).replace(/:\d+$/, '');
}

export interface SubagentKind {
  name: string;
  icon: IconName;
}

const SUBAGENT_KINDS = new Map<string, SubagentKind>([
  ['subtask', { name: 'Subtask', icon: 'bot' }],
  ['web_search', { name: 'Web search', icon: 'search' }],
  ['web_browse', { name: 'Web browsing', icon: 'globe' }],
  ['pim', { name: 'Mail & calendar', icon: 'mail' }],
  ['code_agent', { name: 'Coding', icon: 'square-terminal' }],
  ['artifact', { name: 'Artifact', icon: 'file-code' }],
]);

export function subagentKind(tool: string): SubagentKind {
  const known = SUBAGENT_KINDS.get(tool);
  if (known) return known;
  const words = tool.replaceAll('_', ' ');
  return { name: words.charAt(0).toUpperCase() + words.slice(1), icon: 'bot' };
}
