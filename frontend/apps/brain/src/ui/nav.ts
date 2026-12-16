import type { IconName } from '@chalie/shared';

export interface SubItem {
  id: string;
  label: string;
  icon?: IconName;
  masterOnly?: boolean;
}

export interface NavItem {
  id: string;
  label: string;
  icon: IconName;
  group: 'cognition' | 'system' | 'you';
  masterOnly?: boolean;
  sub?: SubItem[];
}

export const NAV: NavItem[] = [
  { id: 'providers', label: 'Providers', icon: 'layout-grid', group: 'cognition', masterOnly: true },
  {
    id: 'cognition',
    label: 'Cognition',
    icon: 'brain',
    group: 'cognition',
    sub: [
      { id: 'memory', label: 'Memory', icon: 'history' },
      { id: 'tools', label: 'Tools', icon: 'wrench' },
      { id: 'world', label: 'World state', icon: 'globe' },
      { id: 'personality', label: 'Personality', icon: 'sparkles' },
      { id: 'errors', label: 'Errors', icon: 'triangle-alert', masterOnly: true },
      { id: 'usage', label: 'Usage', icon: 'chart-line' },
    ],
  },
  { id: 'scheduler', label: 'Scheduler', icon: 'calendar', group: 'cognition' },
  { id: 'lists', label: 'Lists', icon: 'list', group: 'cognition' },
  { id: 'capabilities', label: 'Capabilities', icon: 'settings', group: 'system' },
  {
    id: 'policies',
    label: 'Policies',
    icon: 'shield-check',
    group: 'system',
    masterOnly: true,
    sub: [
      { id: 'chat', label: 'Chat' },
      { id: 'background', label: 'Background' },
      { id: 'external', label: 'External agent', masterOnly: true },
    ],
  },
  { id: 'mcp', label: 'MCP', icon: 'server', group: 'system', masterOnly: true },
  { id: 'import-export', label: 'Import / Export', icon: 'database-backup', group: 'system', masterOnly: true },
  { id: 'system', label: 'System', icon: 'network', group: 'system', masterOnly: true },
  { id: 'accounts', label: 'Accounts', icon: 'users', group: 'system', masterOnly: true },
  { id: 'profile', label: 'Profile', icon: 'user', group: 'you' },
];

export function isItemVisible(item: NavItem, isMaster: boolean): boolean {
  return !item.masterOnly || isMaster;
}

export function visibleSubs(item: NavItem, isMaster: boolean): SubItem[] {
  return (item.sub ?? []).filter((sub) => !sub.masterOnly || isMaster);
}