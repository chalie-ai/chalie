// @vitest-environment happy-dom
/**
 * turnSteps — what a step's work says, at its source. Pinned here: the
 * thinking head carries no clock of its own — the duration the footer writes
 * under the reply is the turn's only timer — so a step that thought reads
 * "Thought" whether it was timed or only left traces, and one that never
 * thought says nothing at all.
 */
import { describe, expect, it } from 'vitest';
import type { ConversationMessage } from '../api/conversation';
import { thought } from './turnSteps';

/** A row's thinking, as the API sends it. */
const thinking = (duration_ms: number, traces: string[] = []): ConversationMessage['thinking'] => ({
  traces,
  duration_ms,
  tokens: 0,
});

describe("a step's thinking head", () => {
  it('reads "Thought" for a timed step, and nothing for a step that never thought', () => {
    expect(thought(thinking(9000))).toBe('Thought');
    expect(thought(thinking(24000, ['Table first.']))).toBe('Thought');
    expect(thought(thinking(0, ['Reasoning the provider never timed.']))).toBe('Thought');
    expect(thought(thinking(0))).toBe('');
    expect(thought(null)).toBe('');
    expect(thought(undefined)).toBe('');
  });
});
