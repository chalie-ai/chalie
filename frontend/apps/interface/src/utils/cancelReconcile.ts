import { conversation as convoApi } from '../api/conversation';
import { clearLiveTurn } from './liveActTrail';
import { nextTicket, removeTurn, setTurnWorking, upsertTurnToSurfaces } from './turnDom';

const _inFlight = new Map<string, Promise<boolean>>();

function key(turnId: number, type: string): string {
  return `${type}:${turnId}`;
}

export function reconcileCancelledTurn(turnId: number, type: string): Promise<boolean> {
  const k = key(turnId, type);
  const existing = _inFlight.get(k);
  if (existing) return existing;

  setTurnWorking(turnId, type, false);
  clearLiveTurn(type, turnId);

  const promise = _reconcile(turnId, type).finally(() => {
    _inFlight.delete(k);
  });
  _inFlight.set(k, promise);
  return promise;
}

async function _reconcile(turnId: number, type: string): Promise<boolean> {
  const ticket = nextTicket();
  try {
    const block = await convoApi.thread(turnId, type);
    if (block.type !== type) {
      console.warn(
        '[cancelReconcile] refetched turn', turnId, 'came back as type', block.type,
        'but was requested as', type, '— trusting the fetched type',
      );
    }
    if (block.turns.length) {
      upsertTurnToSurfaces(block, block.type, { force: true, ticket });
      return false;
    }
    removeTurn(turnId, block.type, ticket);
    return true;
  } catch {
    return false;
  }
}
