/**
 * `threadPhase` — a turn's working/done phase for the Scheduler dock. Scheduled
 * turns are not rendered on the thread list, so it reads `turnDom`'s global
 * (document-wide) state for an arbitrary turn_id/type pair rather than
 * scanning a surface.
 */
import { ConfigType } from '@chalie/shared';
import { isTurnDone, isTurnWorking } from './turnDom';

/** A turn's phase: working → done → null (seen / no activity). */
export function threadPhase(turnId: number, type: string = ConfigType.USER): 'working' | 'done' | null {
  if (isTurnWorking(turnId, type)) return 'working';
  if (isTurnDone(turnId, type)) return 'done';
  return null;
}
