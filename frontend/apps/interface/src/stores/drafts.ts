import { computed, reactive, ref } from 'vue';
import { defineStore } from 'pinia';
import { webPlatformAdapter } from '@chalie/shared';
import type { QuoteBlock } from '../utils/quoteBlocks';

const MAX_UPLOAD_BYTES = 1024 ** 3;

export interface DraftFile {
  file: File;
  dataUrl: string | null;
}

export interface Draft {
  text: string;
  blocks: QuoteBlock[];
  files: DraftFile[];
  notice: string | null;
}

export function isImage(file: File): boolean {
  return file.type.startsWith('image/');
}

function emptyDraft(): Draft {
  return { text: '', blocks: [], files: [], notice: null };
}

function tooLargeNotice(refused: string[]): string | null {
  if (refused.length === 1) return `${refused[0]} cannot be uploaded because it is too large.`;
  if (refused.length > 1) return `${refused.length} files cannot be uploaded because they are too large.`;
  return null;
}

async function loadThumbnail(entry: DraftFile): Promise<void> {
  if (!isImage(entry.file)) return;
  entry.dataUrl = await webPlatformAdapter.readFileAsDataURL(entry.file).catch(() => null);
}

export const useDraftsStore = defineStore('drafts', () => {
  const byBox = ref<Record<string, Draft>>({});
  const sending = ref(new Set<Draft>());

  const holdsFiles = computed(() =>
    [...Object.values(byBox.value), ...sending.value].some((draft) => draft.files.length > 0),
  );

  function open(box: string): Draft {
    byBox.value[box] ??= emptyDraft();
    return byBox.value[box];
  }

  function addFiles(draft: Draft, files: FileList | File[], limit: number): void {
    const room = limit - draft.files.length;
    if (room <= 0) return;
    const refused: string[] = [];
    let total = draft.files.reduce((sum, entry) => sum + entry.file.size, 0);
    for (const file of Array.from(files).slice(0, room)) {
      if (total + file.size > MAX_UPLOAD_BYTES) {
        refused.push(file.name);
        continue;
      }
      const entry = reactive<DraftFile>({ file, dataUrl: null });
      draft.files.push(entry);
      total += file.size;
      void loadThumbnail(entry);
    }
    draft.notice = tooLargeNotice(refused);
  }

  function giveBack(draft: Draft, returned: Omit<Draft, 'notice'>): void {
    draft.text = [returned.text, draft.text].filter(Boolean).join('\n');
    draft.blocks = [...returned.blocks, ...draft.blocks];
    draft.files = [...returned.files, ...draft.files];
  }

  async function send(draft: Draft, deliver: (draft: Draft) => Promise<boolean>): Promise<boolean> {
    const leaving = { ...draft };
    Object.assign(draft, emptyDraft());
    sending.value.add(leaving);
    const sent = await deliver(leaving);
    sending.value.delete(leaving);
    if (!sent) giveBack(draft, leaving);
    return sent;
  }

  function move(from: string, to: string): void {
    byBox.value[to] = open(from);
    drop(from);
  }

  function drop(box: string): void {
    delete byBox.value[box];
  }

  return { byBox, sending, holdsFiles, open, send, move, addFiles, giveBack, drop };
});
