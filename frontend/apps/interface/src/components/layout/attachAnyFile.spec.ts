// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import type { VueWrapper } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { getWebSocket } from '@chalie/shared';
import InputDock from './InputDock.vue';

interface Post {
  path: string;
  files: File[];
}

const posts: Post[] = [];

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
}

async function fakeBackend(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  const url = new URL(String(input), 'http://chalie.test');
  if (url.pathname.startsWith('/api/threads/settings/')) {
    return json({ success: true, result: { provider_id: 1, thinking_level: 'medium', thread_id: null } });
  }
  if (init?.method === 'POST' && /^\/api\/threads\/-?\d+$/.test(url.pathname)) {
    const form = init.body as FormData;
    posts.push({ path: url.pathname, files: form.getAll('files') as File[] });
    return json({ success: true, result: { thread_id: 7, type: 'user' } });
  }
  return json({ error: 'unrouted' }, 404);
}

class OpenSocket {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSED = 3;
  readyState = OpenSocket.CONNECTING;
  onopen: (() => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    queueMicrotask(() => {
      this.readyState = OpenSocket.OPEN;
      this.onopen?.();
    });
  }
  close(): void {
    this.readyState = OpenSocket.CLOSED;
    this.onclose?.();
  }
}

function unifiBackup(name: string): File {
  return new File([new Uint8Array([0x55, 0x4e, 0x46, 0x00, 0xff, 0x10])], name, { type: '' });
}

let wrapper: VueWrapper | null = null;

beforeEach(async () => {
  setActivePinia(createPinia());
  posts.length = 0;
  const store = new Map<string, string>([
    ['chalie.access_token', 'test-access-token'],
    ['chalie.access_expires_at', String(Date.now() + 900_000)],
  ]);
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => void store.set(key, String(value)),
    removeItem: (key: string) => void store.delete(key),
    clear: () => store.clear(),
  });
  vi.stubGlobal('fetch', fakeBackend);
  vi.stubGlobal('WebSocket', OpenSocket);
  getWebSocket().connect();
  await flushPromises();
});

afterEach(() => {
  wrapper?.unmount();
  wrapper = null;
  getWebSocket().close();
  vi.unstubAllGlobals();
  document.body.innerHTML = '';
});

describe('attaching a file through the attach button', () => {
  // Bug reported on 2026-11-22: a file outside a fixed list of types, such as a router backup, could be dropped on the chat but not picked with the attach button
  it('offers every file type, and a picked file the app has never heard of is sent like a dropped one', async () => {
    wrapper = mount(InputDock, { props: { dockId: 'main_spine_dock' }, attachTo: document.body });
    await flushPromises();

    const picker = document.querySelector<HTMLInputElement>('#attachFileInput')!;
    let opened = 0;
    picker.addEventListener('click', () => { opened += 1; });
    await wrapper.get('button[aria-label="Attach"]').trigger('click');
    expect(opened).toBe(1);
    expect(picker.hasAttribute('accept')).toBe(false);

    const picked = new DataTransfer();
    picked.items.add(unifiBackup('UniFi.unf'));
    picker.files = picked.files;
    picker.dispatchEvent(new Event('change'));
    const dropped = new DataTransfer();
    dropped.items.add(unifiBackup('site-two.unf'));
    const drop = new DragEvent('drop', { cancelable: true });
    Object.defineProperty(drop, 'dataTransfer', { value: dropped });
    document.dispatchEvent(drop);
    await flushPromises();

    const chips = [...document.querySelectorAll('#imagePreview .image-preview__doc-name')].map((el) => el.textContent);
    expect(chips).toEqual(['UniFi.unf', 'site-two.unf']);

    await wrapper.get('button[aria-label="Send message"]').trigger('click');
    await flushPromises();
    expect(posts).toHaveLength(1);
    expect(posts[0].path).toBe('/api/threads/-1');
    expect(posts[0].files.map((f) => f.name)).toEqual(['UniFi.unf', 'site-two.unf']);
    expect([...new Uint8Array(await posts[0].files[0].arrayBuffer())]).toEqual([0x55, 0x4e, 0x46, 0x00, 0xff, 0x10]);
    expect(document.querySelectorAll('#imagePreview .image-preview__doc-name')).toHaveLength(0);
  });
});
