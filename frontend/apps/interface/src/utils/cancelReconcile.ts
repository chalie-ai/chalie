import { conversation as convoApi } from '../api/conversation';
import { clearLiveTurn } from './liveActTrail';
import { nextTicket, removeTurn, setTurnWorking, upsertTurnToSurfaces } from './turnDom';

const _inFlight = new Map<string, Promise<boolean>>();
const _superseded = new Set<string>();
const _keep = new Set<string>();

function key(turnId: number, type: string): string {
  return `${type}:${turnId}`;
}

export function supersedeReconcile(turnId: number, type: string): boolean {
  const k = key(turnId, type);
  const kept = _keep.delete(k);
  if (!_inFlight.has(k)) return kept;
  _superseded.add(k);
  return true;
}

export function keepOnCancel(turnId: number, type: string): () => void {
  const k = key(turnId, type);
  _keep.add(k);
  return () => {
    _keep.delete(k);
  };
}

export function reconcileCancelledTurn(turnId: number, type: string): Promise<boolean> {
  const k = key(turnId, type);
  const existing = _inFlight.get(k);
  if (existing) return existing;

  setTurnWorking(turnId, type, false);
  clearLiveTurn(type, turnId);

  const promise = _reconcile(turnId, type).finally(() => {
    _inFlight.delete(k);
    _superseded.delete(k);
  });
  _inFlight.set(k, promise);
  return promise;
}

async function _reconcile(turnId: number, type: string): Promise<boolean> {
  const k = key(turnId, type);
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
    if (_superseded.has(k) || _keep.has(k)) return false;
    removeTurn(turnId, block.type, ticket);
    return true;
  } catch {
    return false;
  }
}
