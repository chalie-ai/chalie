import { defineStore } from 'pinia';
import { deleteArtifact, listArtifacts, setArtifactVisibility } from '../api/artifacts';
import type { Artifact, ArtifactVisibility } from '../api/artifacts';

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
        console.warn('[Artifacts] Couldn\'t share that artifact', err);
        return;
      }
      this.items = this.items.map((item) => (item.name === name ? { ...item, visibility } : item));
    },

    async remove(name: string): Promise<void> {
      try {
        await deleteArtifact(name);
      } catch (err) {
        console.warn('[Artifacts] Couldn\'t delete that artifact', err);
        return;
      }
      this.items = this.items.filter((item) => item.name !== name);
      if (this.previewName === name) this.previewName = null;
    },
  },
});
