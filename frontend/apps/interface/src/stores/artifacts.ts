import { defineStore } from 'pinia';
import { deleteArtifact, listArtifacts, setArtifactVisibility } from '../api/artifacts';
import type { Artifact, ArtifactVisibility } from '../api/artifacts';

function artifactLink(name: string): string {
  return `${window.location.origin}/artifacts/${encodeURIComponent(name)}`;
}

export const useArtifactsStore = defineStore('artifacts', {
  state: () => ({
    galleryOpen: false,
    previewName: null as string | null,
    items: [] as Artifact[],
  }),

  actions: {
    closeGallery(): void {
      this.galleryOpen = false;
    },

    toggleGallery(): void {
      this.galleryOpen = !this.galleryOpen;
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
      this.closeGallery();
    },

    closePreview(): void {
      this.previewName = null;
    },

    async copyLink(name: string): Promise<void> {
      if (!navigator.clipboard) {
        console.warn('[Artifacts] Copy failed');
        return;
      }
      await navigator.clipboard.writeText(artifactLink(name)).catch((err: unknown) => {
        console.warn('[Artifacts] Copy failed', err);
      });
    },

    openInTab(name: string): void {
      window.open(artifactLink(name), '_blank', 'noopener');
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
