const SKILL_TOKEN_PATTERN_SOURCE = '(^|\\W)(\\/[a-z0-9-]+)(?![\\w-])';

export interface TextPart {
  text: string;
  skill: boolean;
}

export function splitSkillTokens(text: string, names: ReadonlySet<string>): TextPart[] {
  const pattern = new RegExp(SKILL_TOKEN_PATTERN_SOURCE, 'gi');
  const parts: TextPart[] = [];
  let plain = '';

  const flush = (): void => {
    if (!plain) return;
    parts.push({ text: plain, skill: false });
    plain = '';
  };

  let at = 0;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(text)) !== null) {
    const start = match.index + match[1].length;
    const token = match[2];
    if (!names.has(token.slice(1).toLowerCase())) continue;
    plain += text.slice(at, start);
    at = start + token.length;
    flush();
    parts.push({ text: token, skill: true });
  }
  plain += text.slice(at);
  flush();
  return parts;
}

export function hasSkillCandidate(text: string): boolean {
  const pattern = new RegExp(SKILL_TOKEN_PATTERN_SOURCE, 'i');
  return pattern.test(text);
}
