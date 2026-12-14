import { api } from '@chalie/shared';
import { fetchAllPages } from './pagination';

export interface Project {
  id: number;
  name: string;
  colour: string;
}

export const PROJECT_COLOURS = ['red', 'orange', 'amber', 'green', 'teal', 'blue', 'violet', 'slate'] as const;

interface SingleEnvelope<T> {
  success: true;
  result: T;
}

export const projects = {
  async all(): Promise<Project[]> {
    return fetchAllPages<Project>('/api/projects/all');
  },

  create(name: string, colour: string): Promise<Project> {
    return api.post<SingleEnvelope<Project>>('/api/projects/-1', { name, colour }).then((body) => body.result);
  },
};
