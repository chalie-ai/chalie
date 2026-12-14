import { defineStore } from 'pinia';
import { HttpError } from '@chalie/shared';
import { deleteArtifact, listArtifacts, setArtifactVisibility } from '../api/artifacts';
import type { Artifact, ArtifactVisibility } from '../api/artifacts';
import { showToast } from '../utils/toast';

function reason(action: string, err: unknown): string {
  return err instanceof HttpError && err.error ? err.error : `Couldn't ${action}`;
}

export const useArtifactsStore = defineStore('artifacts', {
  state: () => ({
    drawerOpen: false,
    previewName: null as string | null,
    items: [] as Artifact[],
  }),

  actions: {
    closeDrawer(): void {
      this.drawerOpen = false;
    },

    toggleDrawer(): void {
      this.drawerOpen = !this.drawerOpen;
    },

    async load(): Promise<void> {
      try {
        this.items = await listArtifacts();
      } catch (err) {
        console.warn('[artifacts] load failed:', err);
      }
    },

    openPreview(name: string): void {
      this.previewName = name;
      this.closeDrawer();
    },

    closePreview(): void {
      this.previewName = null;
    },

    async setVisibility(name: string, visibility: ArtifactVisibility): Promise<void> {
      try {
        await setArtifactVisibility(name, visibility);
      } catch (err) {
        showToast(reason('share that artifact', err));
        return;
      }
      this.items = this.items.map((item) => (item.name === name ? { ...item, visibility } : item));
    },

    async remove(name: string): Promise<void> {
      try {
        await deleteArtifact(name);
      } catch (err) {
        showToast(reason('delete that artifact', err));
        return;
      }
      this.items = this.items.filter((item) => item.name !== name);
      if (this.previewName === name) this.previewName = null;
    },
  },
});
