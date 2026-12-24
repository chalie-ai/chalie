import { defineStore } from 'pinia';
import { webPlatformAdapter } from '@chalie/shared';

export const MAX_ATTACHMENTS = 10;
export const MAX_UPLOAD_BYTES = 1024 ** 3;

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
    notice: null as string | null,
  }),

  actions: {
    async addFiles(files: FileList | File[], limit: number): Promise<void> {
      const room = Math.max(0, Math.min(MAX_ATTACHMENTS, limit) - this._entries.length);
      const refused: string[] = [];
      let added = false;
      for (const file of Array.from(files).slice(0, room)) {
        if (await this._addFile(file)) added = true;
        else refused.push(file.name);
      }
      if (refused.length === 1) {
        this.notice = `${refused[0]} cannot be uploaded because it is too large.`;
      } else if (refused.length > 1) {
        this.notice = `${refused.length} files cannot be uploaded because they are too large.`;
      } else if (added) {
        this.notice = null;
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
      this.notice = null;
    },

    getFiles(): File[] {
      return this._entries.map((e) => e.file);
    },

    clear(): void {
      this._entries = [];
      this.previews = [];
      this.notice = null;
    },

    async _addFile(file: File): Promise<boolean> {
      if (!this._fitsWithinLimit(file)) return false;
      const isImage = file.type.startsWith('image/');
      let dataUrl: string | null = null;
      if (isImage) {
        try {
          dataUrl = await webPlatformAdapter.readFileAsDataURL(file);
        } catch {
        }
      }
      if (!this._fitsWithinLimit(file)) return false;
      const preview: AttachmentPreview = { filename: file.name, dataUrl, isImage };
      this._entries.push({ file, preview });
      this.previews.push(preview);
      return true;
    },

    _fitsWithinLimit(file: File): boolean {
      const total = this._entries.reduce((sum, entry) => sum + entry.file.size, 0);
      return total + file.size <= MAX_UPLOAD_BYTES;
    },
  },
});
