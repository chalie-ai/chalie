import { fetchAllPages } from './pagination';

export interface Skill {
  name: string;
  description: string;
}

export const skills = {
  all(): Promise<Skill[]> {
    return fetchAllPages<Skill>('/api/skills/all');
  },
};
