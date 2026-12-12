import { defineStore } from 'pinia';
import { webPlatformAdapter } from '@chalie/shared';

export const MAX_ATTACHMENTS = 10;

export interface AttachmentPreview {
  filename: string;
  dataUrl: string | null;
  isImage: boolean;
}

interface AttachmentEntry {
  file: File;
  preview: AttachmentPreview;
}

export const useAttachmentsStore = defineStore('attachments', {
  state: () => ({
    _entries: [] as AttachmentEntry[],
    previews: [] as AttachmentPreview[],
  }),

  actions: {
    async addFiles(files: FileList | File[], limit: number): Promise<void> {
      const room = Math.max(0, Math.min(MAX_ATTACHMENTS, limit) - this._entries.length);
      for (const file of Array.from(files).slice(0, room)) {
        await this._addFile(file);
      }
    },

    applyLimit(limit: number): void {
      const cap = Math.max(0, Math.min(MAX_ATTACHMENTS, limit));
      if (this._entries.length <= cap) return;
      this._entries.splice(cap);
      this.previews.splice(cap);
    },

    remove(index: number): void {
      if (index < 0 || index >= this._entries.length) return;
      this._entries.splice(index, 1);
      this.previews.splice(index, 1);
    },

    getFiles(): File[] {
      return this._entries.map((e) => e.file);
    },

    clear(): void {
      this._entries = [];
      this.previews = [];
    },

    async _addFile(file: File): Promise<void> {
      const isImage = file.type.startsWith('image/');
      let dataUrl: string | null = null;
      if (isImage) {
        try {
          dataUrl = await webPlatformAdapter.readFileAsDataURL(file);
        } catch {
        }
      }
      const preview: AttachmentPreview = { filename: file.name, dataUrl, isImage };
      this._entries.push({ file, preview });
      this.previews.push(preview);
    },
  },
});
