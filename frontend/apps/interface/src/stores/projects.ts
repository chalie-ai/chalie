/**
 * Projects store — the person's own labels for their threads (never shown to
 * the LLM).
 *
 * The project menu and the feed's group headers read the SAME list: one
 * `load` fills both, and a `create` inserts into it, so a label the person
 * just made is selectable without a re-read. `list` is kept sorted A–Z by name,
 * case-insensitively, so neither surface sorts for itself. A thread's
 * `project_id` resolves through `byId`; null is Uncategorised.
 */
import { ref } from 'vue';
import { defineStore } from 'pinia';
import { HttpError } from '@chalie/shared';
import { projects as projectsApi } from '../api/projects';
import type { Project } from '../api/projects';

/** Shown when a create fails for a reason the backend did not word. */
const CREATE_FAILED = "Couldn't create the project.";

/** Case-insensitive A–Z — the order the menu and the feed both list in. */
function byName(a: Project, b: Project): number {
  return a.name.localeCompare(b.name, undefined, { sensitivity: 'base' });
}

export const useProjectsStore = defineStore('projects', () => {
  const list = ref<Project[]>([]);

  /** The single in-flight `load`, shared by concurrent callers. Plain
   *  bookkeeping, never read reactively; cleared on success AND on failure, so
   *  a failed read leaves the next call free to retry. */
  let inflight: Promise<void> | null = null;

  /** Read every project — once per session, however many surfaces ask. */
  function load(): Promise<void> {
    if (!inflight) {
      inflight = projectsApi
        .all()
        .then((rows) => {
          list.value = [...rows].sort(byName);
        })
        .catch((err: unknown) => {
          console.error('[Projects] Load failed:', err);
        })
        .finally(() => {
          inflight = null;
        });
    }
    return inflight;
  }

  /** The project a thread's `project_id` names — undefined for null (the
   *  Uncategorised group) or an id no longer in the list. */
  function byId(id: number | null | undefined): Project | undefined {
    if (id == null) return undefined;
    return list.value.find((project) => project.id === id);
  }

  /** Insert keeping the A–Z order, so the new label sits where the menu shows
   *  it rather than at the end. */
  function insertSorted(project: Project): void {
    const at = list.value.findIndex((other) => byName(project, other) < 0);
    if (at === -1) list.value.push(project);
    else list.value.splice(at, 0, project);
  }

  /**
   * Create a project and add it to the list. Returns the new project, or the
   * message to show the person when the server refused it — its own reason for
   * a 422 (empty name, name over 40 chars, colour outside the presets) or a 409
   * (the name is taken), since those are the ones worth reading.
   */
  async function create(name: string, colour: string): Promise<Project | string> {
    let project: Project;
    try {
      project = await projectsApi.create(name, colour);
    } catch (err) {
      console.error('[Projects] Create failed:', err);
      return err instanceof HttpError && err.error ? err.error : CREATE_FAILED;
    }
    insertSorted(project);
    return project;
  }

  return { list, load, byId, create };
});
