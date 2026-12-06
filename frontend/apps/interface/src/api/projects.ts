import { api } from '@chalie/shared';

/** A label the person files threads under; never shown to the LLM. */
export interface Project {
  id: number;
  name: string;
  /** One of the `PROJECT_COLOURS` keys — a key, never a hex value. */
  colour: string;
}

/** Mirrors the backend's preset colour set; each key has a `--project-<key>` fill token in styles/interface.scss. */
export const PROJECT_COLOURS = ['red', 'orange', 'amber', 'green', 'teal', 'blue', 'violet', 'slate'] as const;

interface ListingEnvelope<T> {
  success: true;
  result: T[];
  pagination: { page: number; limit: number; total: number };
}

interface SingleEnvelope<T> {
  success: true;
  result: T;
}

/** The most rows the server returns on one page. */
const PAGE_LIMIT = 100;

export const projects = {
  /** GET /api/projects/all — every project, read page by page until the
   *  listing's total is reached. */
  async all(): Promise<Project[]> {
    const rows: Project[] = [];
    for (let page = 1; ; page++) {
      const body = await api.get<ListingEnvelope<Project>>(`/api/projects/all?page=${page}&limit=${PAGE_LIMIT}`);
      rows.push(...body.result);
      if (body.result.length === 0 || rows.length >= body.pagination.total) return rows;
    }
  },

  /**
   * POST /api/projects/-1 — create a project (`-1` is the backend's "no row
   * yet" id). A name the server will not take — empty, over 40 chars, or a
   * colour outside `PROJECT_COLOURS` — is a 422, and a name another project
   * already has (compared case-insensitively) a 409; both reject as an
   * HttpError carrying the server's reason.
   */
  create(name: string, colour: string): Promise<Project> {
    return api.post<SingleEnvelope<Project>>('/api/projects/-1', { name, colour }).then((body) => body.result);
  },
};
