import { ref } from 'vue';
import { defineStore } from 'pinia';
import { HttpError } from '@chalie/shared';
import { projects as projectsApi } from '../api/projects';
import type { Project } from '../api/projects';

const CREATE_FAILED = "Couldn't create the project.";

function byName(a: Project, b: Project): number {
  return a.name.localeCompare(b.name, undefined, { sensitivity: 'base' });
}

export const useProjectsStore = defineStore('projects', () => {
  const list = ref<Project[]>([]);

  let inflight: Promise<void> | null = null;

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

  function byId(id: number | null | undefined): Project | undefined {
    if (id == null) return undefined;
    return list.value.find((project) => project.id === id);
  }

  function insertSorted(project: Project): void {
    const at = list.value.findIndex((other) => byName(project, other) < 0);
    if (at === -1) list.value.push(project);
    else list.value.splice(at, 0, project);
  }

  function apply(project: Project): void {
    if (list.value.some((other) => other.id === project.id)) return;
    insertSorted(project);
  }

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

  return { list, load, byId, apply, create };
});
