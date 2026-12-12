import type { ToolCallDetail, ToolCallPage } from '../api/conversation';
import { callKind, type CallKind, type CallView } from './toolCatalog';

export interface DiffLine {
  op: 'same' | 'add' | 'remove';
  text: string;
}

export interface DetailField {
  label: string;
  value: string;
  nested: boolean;
}

export type ToolDetailView =
  | { kind: 'command'; command: string }
  | { kind: 'edit'; path: string; diff: DiffLine[] }
  | { kind: 'write'; path: string; contents: string; diff: DiffLine[] }
  | { kind: 'read'; source: string; chars: string }
  | { kind: 'browser'; heading: string; fields: DetailField[]; pages: ToolCallPage[] }
  | { kind: 'browse'; fields: DetailField[]; pages: ToolCallPage[] }
  | { kind: 'delegate'; fields: DetailField[] }
  | { kind: 'email'; heading: string; fields: DetailField[] }
  | { kind: 'fields'; heading: string; fields: DetailField[] };

type Params = ToolCallDetail['params'];

const EMAIL_FIELDS = [
  'to', 'cc', 'subject', 'body', 'uid', 'operation', 'sender', 'keyword', 'date_from', 'date_to', 'attachments',
];

const DELEGATE_FIELDS = ['instructions', 'name', 'prompt'];

const MAX_DIFF_CELLS = 1_000_000;

const BUILDERS: Record<CallView, (detail: ToolCallDetail, kind: CallKind) => ToolDetailView> = {
  command: ({ params }) => ({ kind: 'command', command: text(params.command) }),
  edit: ({ params }) => ({ kind: 'edit', path: text(params.path), diff: editsDiff(params) }),
  write: ({ params, result }) => ({
    kind: 'write',
    path: text(params.path),
    contents: text(params.contents),
    diff: createdFile(result) ? splitLines(text(params.contents)).map(added) : [],
  }),
  read: ({ params }) => ({
    kind: 'read',
    source: text(params.source),
    chars: charWindow(text(params.offset), text(params.length)),
  }),
  browser: ({ params, pages }, kind) => ({
    kind: 'browser',
    heading: text(params.action),
    fields: fieldsOf(params, kind.fields ?? []),
    pages,
  }),
  browse: ({ params, pages }) => ({ kind: 'browse', fields: fieldsOf(params, DELEGATE_FIELDS), pages }),
  delegate: ({ params }) => ({ kind: 'delegate', fields: fieldsOf(params, DELEGATE_FIELDS) }),
  email: ({ params }) => ({ kind: 'email', heading: text(params.action), fields: fieldsOf(params, EMAIL_FIELDS) }),
};

export function toolDetailView(detail: ToolCallDetail): ToolDetailView {
  const kind = callKind(detail);
  return kind.view ? BUILDERS[kind.view](detail, kind) : argumentsView(detail.params);
}

function argumentsView({ action, ...rest }: Params): ToolDetailView {
  return { kind: 'fields', heading: text(action), fields: fieldsOf(rest, Object.keys(rest)) };
}

function fieldsOf(params: Params, keys: readonly string[]): DetailField[] {
  return keys.filter((key) => !isEmpty(params[key])).map((key) => ({ label: labelOf(key), ...shown(params[key]) }));
}

function labelOf(key: string): string {
  return key.charAt(0).toUpperCase() + key.slice(1).replaceAll('_', ' ');
}

function isEmpty(value: unknown): boolean {
  if (value == null || value === '') return true;
  return typeof value === 'object' && Object.keys(value).length === 0;
}

function shown(value: unknown): Pick<DetailField, 'value' | 'nested'> {
  if (typeof value !== 'object' || value === null) return { value: text(value), nested: false };
  if (Array.isArray(value) && value.every((v) => typeof v === 'string')) return { value: value.join('\n'), nested: false };
  return { value: JSON.stringify(value, null, 2), nested: true };
}

function text(value: unknown): string {
  if (value == null) return '';
  return typeof value === 'object' ? JSON.stringify(value, null, 2) : String(value);
}

function charWindow(offset: string, length: string): string {
  const start = Number(offset) || 0;
  const count = Number(length) || 0;
  if (!start && !count) return '';
  if (!count) return `from char ${start}`;
  if (!start) return `first ${count} chars`;
  return `chars ${start}–${start + count}`;
}

function createdFile(result: string | null): boolean {
  const body = result?.split('\n')[1];
  if (!body) return false;
  let parsed: unknown;
  try {
    parsed = JSON.parse(body);
  } catch {
    return false;
  }
  return typeof parsed === 'object' && parsed !== null && (parsed as { created?: unknown }).created === true;
}

function editsDiff(params: Params): DiffLine[] {
  const edits: unknown[] = Array.isArray(params.edits) ? params.edits : [params];
  return edits.flatMap((edit) => {
    const { search, replace } = (edit ?? {}) as { search?: unknown; replace?: unknown };
    return lineDiff(text(search), text(replace));
  });
}

function splitLines(value: string): string[] {
  return value === '' ? [] : value.replace(/\r?\n$/, '').split(/\r?\n/);
}

const added = (line: string): DiffLine => ({ op: 'add', text: line });
const removed = (line: string): DiffLine => ({ op: 'remove', text: line });

export function lineDiff(before: string, after: string): DiffLine[] {
  const a = splitLines(before);
  const b = splitLines(after);
  if ((a.length + 1) * (b.length + 1) > MAX_DIFF_CELLS) return [...a.map(removed), ...b.map(added)];
  return walkDiff(a, b, lcsTable(a, b));
}

function lcsTable(a: readonly string[], b: readonly string[]): Uint32Array {
  const w = b.length + 1;
  const table = new Uint32Array((a.length + 1) * w);
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      const cell = i * w + j;
      table[cell] = a[i] === b[j] ? table[cell + w + 1] + 1 : Math.max(table[cell + w], table[cell + 1]);
    }
  }
  return table;
}

function walkDiff(a: readonly string[], b: readonly string[], table: Uint32Array): DiffLine[] {
  const w = b.length + 1;
  const diff: DiffLine[] = [];
  let i = 0;
  let j = 0;
  while (i < a.length && j < b.length) {
    if (a[i] === b[j]) {
      diff.push({ op: 'same', text: a[i] });
      i += 1;
      j += 1;
    } else if (table[(i + 1) * w + j] >= table[i * w + j + 1]) {
      diff.push(removed(a[i]));
      i += 1;
    } else {
      diff.push(added(b[j]));
      j += 1;
    }
  }
  return [...diff, ...a.slice(i).map(removed), ...b.slice(j).map(added)];
}
