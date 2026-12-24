import type { IconName } from '@chalie/shared';
import type { StepCall } from './turnSteps';
import { subagentKind } from './delegateChannel';

export type CallView = 'command' | 'edit' | 'write' | 'read' | 'browser' | 'browse' | 'delegate' | 'email';

export interface CallKind {
  key: string;
  group?: string;
  icon: IconName;
  one: string;
  many: string;
  running?: Pick<CallKind, 'one' | 'many'>;
  target?: string;
  hidden?: boolean;
  view?: CallView;
  fields?: string[];
}

const kind = (key: string, icon: IconName, one: string, many: string, target?: string): CallKind => ({
  key, icon, one, many, target,
});

const times = (key: string, icon: IconName, phrase: string): CallKind => kind(key, icon, phrase, `${phrase} {n} times`);

const viewed = (view: CallView, kinds: CallKind[]): CallKind[] => kinds.map((k) => ({ ...k, view }));

const showing = (k: CallKind, ...fields: string[]): CallKind => ({ ...k, fields });

const agent = (key: string, view: CallView): CallKind => ({
  ...kind(key, subagentKind(key.replace(/\..*/, '')).icon, 'spawned 1 agent', 'spawned {n} agents'), group: 'agent', view,
  running: { one: 'spawning 1 agent', many: 'spawning {n} agents' },
});

export const VISION_KEY = 'vision';

export const VISION_IMAGE_FIELD = 'image';

const VIDEO_EXTENSIONS = [
  'mp4', 'm4v', 'mov', 'qt', 'webm', 'mkv', 'avi', 'mpg', 'mpeg', 'vob', 'flv', 'wmv', 'asf', '3gp', '3g2',
];

export function isVideoPath(path: string): boolean {
  const dot = path.lastIndexOf('.');
  return dot >= 0 && VIDEO_EXTENSIONS.includes(path.slice(dot + 1).toLowerCase());
}

const KINDS: CallKind[] = [
  { ...times('plan', 'list-todo', 'updated the plan'), hidden: true },
  { ...kind('bash', 'square-terminal', 'ran 1 command', 'ran {n} commands'), view: 'command' },
  { ...kind('write_file', 'file-plus', 'wrote 1 file', 'wrote {n} files', 'path'), view: 'write' },
  { ...kind('edit_file', 'file-pen-line', 'edited 1 file', 'edited {n} files', 'path'), view: 'edit' },
  { ...kind('read', 'file-text', 'read 1 file', 'read {n} files', 'source'), view: 'read' },
  kind('delete', 'trash-2', 'deleted 1 item', 'deleted {n} items', 'path'),
  kind('make_dir', 'folder-plus', 'created 1 folder', 'created {n} folders', 'path'),
  kind('move', 'folder-input', 'moved 1 item', 'moved {n} items', 'current_path'),
  kind('set_permissions', 'lock', 'changed permissions on 1 item', 'changed permissions on {n} items', 'path'),
  kind('run_script', 'file-code', 'ran 1 script', 'ran {n} scripts', 'path'),
  kind('image_preview', 'image', 'showed 1 image', 'showed {n} images', 'file_path'),
  kind('artifact_share', 'share-2', 'shared 1 artifact', 'shared {n} artifacts', 'name'),
  times('artifact_search', 'folder-search', 'searched your artifacts'),
  kind('artifact_modify.set_public', 'globe', 'made 1 artifact public', 'made {n} artifacts public', 'name'),
  kind('artifact_modify.set_private', 'lock', 'hid 1 artifact', 'hid {n} artifacts', 'name'),
  kind('artifact_modify.delete', 'trash-2', 'deleted 1 artifact', 'deleted {n} artifacts', 'name'),
  kind(VISION_KEY, 'eye', 'looked at 1 image', 'looked at {n} images', VISION_IMAGE_FIELD),
  kind('vision.video', 'play', 'watched 1 video', 'watched {n} videos', VISION_IMAGE_FIELD),
  kind('web_fetch', 'file-down', 'fetched 1 page', 'fetched {n} pages', 'url'),
  times('search_files', 'file-search', 'searched files'),
  times('search', 'search', 'searched the web'),
  times('news', 'newspaper', 'searched the news'),
  times('image_search', 'images', 'searched for images'),
  times('video_search', 'play', 'searched for videos'),
  times('programming_docs_search', 'book-open-text', 'searched programming docs'),
  times('chalie_docs', 'book-open', "looked up Chalie's docs"),
  times('memory_search', 'brain', 'searched memory'),
  kind('memory_read', 'book-open', 'read 1 memory', 'read {n} memories', 'id'),
  kind('memory_write', 'bookmark-plus', 'saved 1 memory', 'saved {n} memories', 'memories'),
  times('review_tool_calls', 'history', 'reviewed earlier tool calls'),
  times('review_transcript', 'messages-square', 'reviewed the conversation'),
  { ...times('find_tools', 'package-search', 'looked for tools'), hidden: true },
  times('weather', 'cloud-sun', 'checked the weather'),
  times('user_device', 'monitor-smartphone', 'checked your device'),
  kind('timer', 'timer', 'started 1 timer', 'started {n} timers'),
  times('save_synthesis', 'user-round-pen', 'updated the user profile'),
  agent('code_agent', 'delegate'),
  agent('artifact_agent', 'delegate'),
  agent('web_agent', 'delegate'),
  agent('pim_agent', 'delegate'),
  agent('subtask_agent.start', 'delegate'),
  agent('browser_agent', 'browse'),
  times('list_agents', 'bot', 'listed subagents'),
  kind('agent_status', 'bot', 'checked 1 subagent', 'checked {n} subagents', 'agent_id'),
  kind('stop_subagent', 'circle-stop', 'stopped 1 subagent', 'stopped {n} subagents', 'agent_id'),
  kind('message_subagent', 'message-square', 'messaged 1 subagent', 'messaged {n} subagents', 'agent_id'),
  times('message_parent', 'message-square', 'messaged Chalie'),
  {
    ...kind('question', 'message-circle-question-mark', 'asked 1 question', 'asked {n} questions'),
    running: { one: 'asking 1 question', many: 'asking {n} questions' },
  },
  ...viewed('browser', [
    showing(kind('browser.open', 'globe', 'opened 1 page', 'opened {n} pages', 'url'), 'url'),
    showing(kind('browser.read', 'file-text', 'read 1 page', 'read {n} pages'), 'section'),
    showing(times('browser.find', 'text-search', 'searched a page'), 'query'),
    showing(kind('browser.click', 'mouse-pointer-click', 'clicked 1 element', 'clicked {n} elements', 'target'), 'target'),
    showing(kind('browser.fill', 'text-cursor-input', 'filled 1 field', 'filled {n} fields', 'target'), 'target', 'value'),
    showing(kind('browser.select', 'list-checks', 'chose 1 option', 'chose {n} options', 'target'), 'target', 'value'),
    times('browser.scroll', 'arrow-down-up', 'scrolled'),
    times('browser.back', 'arrow-left', 'went back'),
    kind('browser.screenshot', 'camera', 'took 1 screenshot', 'took {n} screenshots'),
    showing(kind('browser.style', 'palette', "inspected 1 element's style", "inspected {n} elements' styles", 'target'), 'target'),
    showing(kind('browser.handoff', 'hand', 'handed 1 page to you', 'handed {n} pages to you'), 'reason'),
  ]),
  times('calendar.list_events', 'calendar-search', 'checked the calendar'),
  kind('calendar.get_event', 'calendar', 'read 1 event', 'read {n} events', 'uid'),
  kind('calendar.create_event', 'calendar-plus', 'created 1 event', 'created {n} events'),
  kind('calendar.update_event', 'calendar-cog', 'updated 1 event', 'updated {n} events', 'uid'),
  kind('calendar.delete_event', 'calendar-x', 'deleted 1 event', 'deleted {n} events', 'uid'),
  times('contacts.list', 'contact', 'searched contacts'),
  kind('contacts.get', 'contact', 'looked up 1 contact', 'looked up {n} contacts', 'identifier'),
  ...viewed('email', [
    times('email.search', 'mail', 'searched email'),
    kind('email.read', 'mail-open', 'read 1 email', 'read {n} emails', 'uid'),
    kind('email.draft', 'square-pen', 'drafted 1 email', 'drafted {n} emails'),
    kind('email.send', 'send', 'sent 1 email', 'sent {n} emails'),
    kind('email.reply', 'reply', 'replied to 1 email', 'replied to {n} emails', 'uid'),
    kind('email.forward', 'forward', 'forwarded 1 email', 'forwarded {n} emails', 'uid'),
    kind('email.download', 'paperclip', 'downloaded attachments from 1 email', 'downloaded attachments from {n} emails', 'uid'),
    kind('email.manage', 'mail-check', 'managed 1 email', 'managed {n} emails', 'uid'),
  ]),
  times('home.list_devices', 'house', 'listed devices'),
  kind('home.get_state', 'house', 'checked 1 device', 'checked {n} devices', 'entity_id'),
  kind('home.control', 'house', 'controlled 1 device', 'controlled {n} devices', 'entity_id'),
  times('home.list_automations', 'house', 'listed automations'),
  kind('home.trigger_automation', 'house', 'ran 1 automation', 'ran {n} automations', 'automation_id'),
  times('home.subscribe_events', 'house', 'watched home events'),
  times('list.list_all', 'list-checks', 'listed your lists'),
  kind('list.create', 'list-checks', 'created 1 list', 'created {n} lists', 'name'),
  kind('list.view', 'list-checks', 'viewed 1 list', 'viewed {n} lists', 'list'),
  kind('list.add', 'list-checks', 'added 1 item', 'added {n} items', 'items'),
  kind('list.check', 'list-checks', 'checked off 1 item', 'checked off {n} items', 'items'),
  kind('list.remove', 'list-checks', 'removed 1 item', 'removed {n} items', 'items'),
  kind('list.clear', 'list-checks', 'cleared 1 list', 'cleared {n} lists', 'list'),
  kind('list.rename', 'list-checks', 'renamed 1 list', 'renamed {n} lists', 'list'),
  kind('list.delete', 'list-checks', 'deleted 1 list', 'deleted {n} lists', 'list'),
  kind('schedule.create', 'calendar-clock', 'scheduled 1 task', 'scheduled {n} tasks'),
  times('schedule.list', 'calendar-clock', 'listed schedules'),
  times('schedule.search', 'calendar-clock', 'searched schedules'),
  kind('schedule.cancel', 'calendar-clock', 'cancelled 1 schedule', 'cancelled {n} schedules', 'item_id'),
  kind('schedule.update', 'calendar-clock', 'updated 1 schedule', 'updated {n} schedules', 'item_id'),
  kind('schedule.enable', 'calendar-clock', 'turned on 1 schedule', 'turned on {n} schedules', 'item_id'),
  kind('schedule.disable', 'calendar-clock', 'paused 1 schedule', 'paused {n} schedules', 'item_id'),
  times('mcp_manager.list', 'plug', 'listed MCP servers'),
  kind('mcp_manager.add', 'plug', 'connected 1 server', 'connected {n} servers', 'name'),
  kind('mcp_manager.enable', 'plug', 'enabled 1 server', 'enabled {n} servers', 'name'),
  kind('mcp_manager.disable', 'unplug', 'disabled 1 server', 'disabled {n} servers', 'name'),
  times('mcp_tools.list', 'blocks', 'listed MCP tools'),
  kind('mcp_tools.activate', 'blocks', 'turned on 1 tool', 'turned on {n} tools', 'tools'),
  times('ubiquiti.list_devices', 'router', 'listed network devices'),
  times('ubiquiti.list_clients', 'router', 'listed clients'),
  times('ubiquiti.list_wifi', 'router', 'listed Wi-Fi networks'),
  times('ubiquiti.list_port_forwards', 'router', 'listed port forwards'),
  times('ubiquiti.list_traffic_rules', 'router', 'listed traffic rules'),
  times('ubiquiti.site_health', 'router', 'checked network health'),
  kind('ubiquiti.device_status', 'router', 'checked 1 device', 'checked {n} devices', 'target'),
  kind('ubiquiti.block_client', 'router', 'blocked 1 client', 'blocked {n} clients', 'target'),
  kind('ubiquiti.unblock_client', 'router', 'unblocked 1 client', 'unblocked {n} clients', 'target'),
  kind('ubiquiti.disconnect_client', 'router', 'disconnected 1 client', 'disconnected {n} clients', 'target'),
  kind('ubiquiti.restart_device', 'router', 'restarted 1 device', 'restarted {n} devices', 'target'),
  kind('ubiquiti.locate_device', 'router', "flashed 1 device's locate light", "flashed {n} devices' locate lights", 'target'),
  kind('ubiquiti.stop_locate_device', 'router', 'stopped locating 1 device', 'stopped locating {n} devices', 'target'),
  kind('ubiquiti.power_cycle_port', 'router', 'power-cycled 1 port', 'power-cycled {n} ports'),
  kind('ubiquiti.update_wifi', 'router', 'updated 1 Wi-Fi network', 'updated {n} Wi-Fi networks', 'wlan_id'),
  kind('ubiquiti.create_port_forward', 'router', 'created 1 port forward', 'created {n} port forwards'),
  kind('ubiquiti.update_port_forward', 'router', 'updated 1 port forward', 'updated {n} port forwards', 'rule_id'),
  kind('ubiquiti.update_traffic_rule', 'router', 'updated 1 traffic rule', 'updated {n} traffic rules', 'rule_id'),
  kind('ubiquiti.authorize_guest', 'router', 'authorized 1 guest', 'authorized {n} guests', 'target'),
];

const CATALOG = new Map(KINDS.map((k) => [k.key, k]));

export const SUMMARY_FIELDS: readonly string[] = ['action', ...new Set(KINDS.flatMap((k) => (k.target ? [k.target] : [])))];

const MCP = kind('_mcp', 'plug', 'used 1 MCP tool', 'used {n} MCP tools');

function unlistedKind(tool: string): CallKind {
  return tool.startsWith('_mcp_') ? MCP : kind(tool, 'wrench', `used ${tool}`, `used ${tool} {n} times`);
}

function visionAction(call: Pick<StepCall, 'tool_name' | 'params'>): string | undefined {
  if (call.tool_name !== VISION_KEY) return undefined;
  const image = call.params?.[VISION_IMAGE_FIELD];
  return typeof image === 'string' && isVideoPath(image) ? 'video' : undefined;
}

export function callKind(call: Pick<StepCall, 'tool_name' | 'params'>): CallKind {
  const action = call.params?.action ?? visionAction(call);
  return CATALOG.get(`${call.tool_name}.${String(action)}`) ?? CATALOG.get(call.tool_name) ?? unlistedKind(call.tool_name);
}
