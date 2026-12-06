/**
 * Token counts on the Usage view read in the largest unit that keeps them short:
 * a count past a thousand million reads in billions, so 1,920 million reads as
 * 1.9B rather than 1920.0M.
 */
import { describe, expect, it } from 'vitest';
import { fmtTokens } from './usageSlots';

describe('fmtTokens', () => {
  it('reads a count past a thousand million in billions', () => {
    expect(fmtTokens(1_920_000_000)).toBe('1.9B');
    expect(fmtTokens(1_000_000_000)).toBe('1.0B');
  });

  it('keeps millions, thousands and small counts in their own units', () => {
    expect(fmtTokens(999_000_000)).toBe('999.0M');
    expect(fmtTokens(34_500)).toBe('34.5K');
    expect(fmtTokens(512)).toBe('512');
  });
});
