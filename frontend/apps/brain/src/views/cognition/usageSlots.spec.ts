import { describe, expect, it } from 'vitest';
import { fmtTokens } from './usageSlots';

describe('fmtTokens', () => {
  // Bug reported on 2026-12-06: a usage count past a billion read as 1920.0M instead of 1.9B
  it('reads a count past a thousand million in billions', () => {
    expect(fmtTokens(1_920_000_000)).toBe('1.9B');
  });
});
