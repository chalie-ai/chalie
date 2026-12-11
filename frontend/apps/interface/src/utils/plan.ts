import type { ConversationMessage, PlanTask } from '../api/conversation';

export function livePlan(messages: ConversationMessage[]): PlanTask[] {
  let plan: PlanTask[] = [];
  let settled = false;

  for (const message of messages) {
    if (message.role === 'user') {
      if (message.joined) continue;
      plan = message.plan ?? [];
      settled = false;
      continue;
    }
    if (message.settled) settled = true;
  }

  return settled ? [] : plan;
}
