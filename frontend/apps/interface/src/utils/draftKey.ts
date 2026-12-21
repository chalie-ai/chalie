import { ConfigType } from '@chalie/shared';

export function draftKey(type: string, threadId: number): string {
  return type === ConfigType.USER ? `chalie:draft:t${threadId}` : `chalie:draft:${type}:t${threadId}`;
}
