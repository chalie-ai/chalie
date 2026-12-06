// @vitest-environment happy-dom
/**
 * PlanCard — the plan's checklist and nothing else: each task's title behind
 * a mark that names its status — a dashed circle to do, a spinning arc in
 * progress, a check-circle done, a slashed circle cancelled — with the status
 * also read out for screen readers. A status change swaps the mark at once.
 */
import { describe, expect, it } from 'vitest';
import { mount } from '@vue/test-utils';
import PlanCard from './PlanCard.vue';
import type { PlanTask } from '../../api/conversation';

function task(number: number, title: string, status: PlanTask['status']): PlanTask {
  return { number, title, task: `do: ${title}`, status };
}

const TASKS: PlanTask[] = [
  task(1, 'Find your location', 'done'),
  task(2, 'Get today\'s forecast', 'in_progress'),
  task(3, 'Check for rain warnings', 'cancelled'),
  task(4, 'Report the weather', 'todo'),
];

function mountCard(tasks: PlanTask[]) {
  return mount(PlanCard, { props: { tasks } });
}

describe('PlanCard', () => {
  it('is the list of tasks alone, every task in order with its status on its row', () => {
    const wrapper = mountCard(TASKS);

    // No head or bar above the tasks: the card's only children are its rows.
    expect([...wrapper.element.children].map((c) => c.classList.contains('plan-task'))).toEqual([true, true, true, true]);
    const rows = wrapper.findAll('.plan-task');
    expect(rows.map((r) => r.find('.plan-task__title').text())).toEqual(TASKS.map((t) => t.title));
    expect(rows.map((r) => r.classes().find((c) => c.startsWith('plan-task--')))).toEqual([
      'plan-task--done', 'plan-task--in_progress', 'plan-task--cancelled', 'plan-task--todo',
    ]);
    expect(rows.map((r) => r.find('.plan-task__status').text())).toEqual([
      ', done', ', in progress', ', cancelled', ', to do',
    ]);
  });

  it('marks a done task with a check, a running one with a spinner, a cancelled one with a slash, and an open one with a dashed circle', () => {
    const wrapper = mountCard(TASKS);
    const marks = wrapper.findAll('.plan-task__mark');

    expect(marks[0]!.find('path').attributes('d')).toBe('m8 12 3 3 5-6');
    expect(marks[1]!.find('.plan-task__spin').exists()).toBe(true);
    expect(marks[2]!.find('path').attributes('d')).toBe('M8 16 16 8');
    expect(marks[3]!.findAll('path')).toHaveLength(8);
    expect(marks[3]!.find('circle').exists()).toBe(false);
    // The mark is decoration — the status is read out with the title.
    expect(marks.every((m) => m.attributes('aria-hidden') === 'true')).toBe(true);
  });

  it('swaps a task\'s mark in place when its status changes, leaving the other marks as they were', async () => {
    const before = [task(1, 'Find your location', 'in_progress'), task(2, 'Report the weather', 'todo')];
    const wrapper = mountCard(before);
    const row = wrapper.findAll('.plan-task')[0]!.element;
    const untouched = wrapper.findAll('.plan-task__mark')[1]!.html();

    await wrapper.setProps({ tasks: [task(1, 'Find your location', 'done'), before[1]!] });

    // The same row, patched in place: its spinner swapped for the check.
    const rows = wrapper.findAll('.plan-task');
    expect(rows[0]!.element).toBe(row);
    expect(rows[0]!.classes()).toContain('plan-task--done');
    expect(rows[0]!.find('.plan-task__spin').exists()).toBe(false);
    expect(rows[0]!.find('path').attributes('d')).toBe('m8 12 3 3 5-6');
    expect(wrapper.findAll('.plan-task__mark')[1]!.html()).toBe(untouched);
  });
});
