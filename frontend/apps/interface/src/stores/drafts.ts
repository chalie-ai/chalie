import { computed, ref } from 'vue';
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

  async function loadThumbnail(entry: DraftFile): Promise<void> {
    if (!isImage(entry.file)) return;
    entry.dataUrl = await webPlatformAdapter.readFileAsDataURL(entry.file).catch(() => null);
  }

  function addFiles(box: string, files: FileList | File[], limit: number): void {
    const draft = open(box);
    const room = limit - draft.files.length;
    if (room <= 0) return;
    const refused: string[] = [];
    let total = draft.files.reduce((sum, entry) => sum + entry.file.size, 0);
    for (const file of Array.from(files).slice(0, room)) {
      if (total + file.size > MAX_UPLOAD_BYTES) {
        refused.push(file.name);
        continue;
      }
      draft.files.push({ file, dataUrl: null });
      total += file.size;
      void loadThumbnail(draft.files[draft.files.length - 1]);
    }
    draft.notice = tooLargeNotice(refused);
  }

  function giveBack(box: string, returned: Omit<Draft, 'notice'>): void {
    const draft = byBox.value[box];
    if (!draft) return;
    draft.text = [returned.text, draft.text].filter(Boolean).join('\n');
    draft.blocks = [...returned.blocks, ...draft.blocks];
    draft.files = [...returned.files, ...draft.files];
  }

  async function send(box: string, deliver: (draft: Draft) => Promise<boolean>): Promise<boolean> {
    const draft = open(box);
    const leaving = { ...draft };
    Object.assign(draft, emptyDraft());
    sending.value.add(leaving);
    const sent = await deliver(leaving);
    sending.value.delete(leaving);
    if (!sent) giveBack(box, leaving);
    return sent;
  }

  function move(from: string, to: string): void {
    byBox.value[to] = open(from);
    drop(from);
  }

  function removeFile(box: string, index: number): void {
    const draft = open(box);
    draft.files.splice(index, 1);
    draft.notice = null;
  }

  function limitFiles(box: string, limit: number): void {
    open(box).files.splice(limit);
  }

  function drop(box: string): void {
    delete byBox.value[box];
  }

  return { byBox, holdsFiles, open, send, move, addFiles, giveBack, removeFile, limitFiles, drop };
});
