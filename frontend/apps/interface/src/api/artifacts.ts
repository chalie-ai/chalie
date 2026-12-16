import { api } from '@chalie/shared';
import { fetchAllPages } from './pagination';

export type ArtifactVisibility = 'private' | 'public';

export interface Artifact {
  name: string;
  visibility: ArtifactVisibility;
  modified: string;
  modified_short: string;
}

export async function listArtifacts(): Promise<Artifact[]> {
  return fetchAllPages<Artifact>('/api/artifacts/all');
}

export async function setArtifactVisibility(
  name: string,
  visibility: ArtifactVisibility,
): Promise<void> {
  await api.post(`/api/artifacts/${encodeURIComponent(name)}`, { visibility });
}

export async function deleteArtifact(name: string): Promise<void> {
  await api.del(`/api/artifacts/${encodeURIComponent(name)}`);
}
