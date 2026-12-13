import { HttpError } from '@chalie/shared';

export function apiErrorMessage(e: unknown, httpFallback: string): string {
  if (e instanceof HttpError) return e.error || httpFallback;
  return 'Network error';
}
