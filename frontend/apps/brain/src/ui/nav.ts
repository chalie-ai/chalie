import type { IconName } from '@chalie/shared';

export interface SubItem {
  id: string;
  label: string;
}

export interface NavItem {
  id: string;
  label: string;
  icon: IconName;
  group: 'cognition' | 'system';
  sub?: SubItem[];
}

export const NAV: NavItem[] = [
  { id: 'providers', label: 'Providers', icon: 'layout-grid', group: 'cognition' },
  {
    id: 'cognition',
    label: 'Cognition',
    icon: 'brain',
    group: 'cognition',
    sub: [
      { id: 'memory', label: 'Memory' },
      { id: 'tools', label: 'Tools' },
      { id: 'world', label: 'World state' },
      { id: 'personality', label: 'Personality' },
      { id: 'errors', label: 'Errors' },
      { id: 'usage', label: 'Usage' },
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
    sub: [
      { id: 'chat', label: 'Chat' },
      { id: 'background', label: 'Background' },
      { id: 'external', label: 'External agent' },
    ],
  },
  { id: 'mcp', label: 'MCP', icon: 'server', group: 'system' },
  { id: 'import-export', label: 'Import / Export', icon: 'database-backup', group: 'system' },
  {
    id: 'system',
    label: 'System',
    icon: 'network',
    group: 'system',
    sub: [
      { id: 'general', label: 'General' },
      { id: 'devices', label: 'Devices' },
    ],
  },
];
