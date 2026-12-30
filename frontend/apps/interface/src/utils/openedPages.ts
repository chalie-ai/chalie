import type { ToolCallChip } from '../api/conversation';
import { isAbsoluteHttpUrl } from './url';

export function openedPages(calls: ToolCallChip[]): string[] {
  return calls
    .filter((c) => c.tool_name === 'web_fetch' && c.state === 'done')
    .map((c) => c.params?.url)
    .filter((url): url is string => typeof url === 'string' && isAbsoluteHttpUrl(url));
}
