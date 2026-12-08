import { Bot, FileCode, Globe, Mail, Search, SquareTerminal } from '@lucide/vue';
import type { LucideIcon } from '@lucide/vue';

const DELEGATE_CHANNEL_PREFIX = 'delegate:';

export function isDelegateChannel(channel: unknown): channel is string {
  return typeof channel === 'string' && channel.startsWith(DELEGATE_CHANNEL_PREFIX);
}

export function delegateName(channel: string): string {
  return channel.slice(DELEGATE_CHANNEL_PREFIX.length).replace(/:\d+$/, '');
}

export interface SubagentKind {
  name: string;
  icon: LucideIcon;
}

const SUBAGENT_KINDS = new Map<string, SubagentKind>([
  ['subtask', { name: 'Subtask', icon: Bot }],
  ['web_search', { name: 'Web search', icon: Search }],
  ['web_browse', { name: 'Web browsing', icon: Globe }],
  ['pim', { name: 'Mail & calendar', icon: Mail }],
  ['code_agent', { name: 'Coding', icon: SquareTerminal }],
  ['artifact', { name: 'Artifact', icon: FileCode }],
]);

export function subagentKind(tool: string): SubagentKind {
  const known = SUBAGENT_KINDS.get(tool);
  if (known) return known;
  const words = tool.replaceAll('_', ' ');
  return { name: words.charAt(0).toUpperCase() + words.slice(1), icon: Bot };
}
