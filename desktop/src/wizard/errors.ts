
export type AppErrorKind =
  | 'invalid_address'
  | 'unreachable'
  | 'not_chalie'
  | 'invalid_credentials'
  | 'rate_limited'
  | 'server_failed'
  | 'config'
  | 'webview'
  | 'install_failed'
  | 'install_running'
  | 'already_running'
  | 'not_ready'
  | 'account_exists'
  | 'invalid_account';

export interface AppError {
  kind: AppErrorKind;
  message?: string;
  retry_after_seconds?: number | null;
  status?: number;
}

const SENTENCES: Record<AppErrorKind, string> = {
  invalid_address: 'That is not a Chalie address. Enter a host name or IP address, with a port only if you changed it, and no path.',
  unreachable: "Can't reach Chalie at that address. Check that it's switched on and the address is right.",
  not_chalie: 'Something answered, but it is not a Chalie server.',
  invalid_credentials: 'That username and password were refused.',
  rate_limited: 'Too many login attempts. Wait a moment and try again.',
  server_failed: 'Chalie answered with an error of its own.',
  config: "The app's settings file could not be read or written.",
  webview: 'The window would not take the session, so the Chalie interface was not opened.',
  install_failed: 'The install did not finish. The detail below says which command stopped it and where to read everything it printed.',
  install_running: 'An install is already running. Wait for it to finish.',
  already_running: 'Chalie is already running on this computer on a different port. Choose it from the list instead.',
  not_ready: 'Chalie was installed and started, but never began answering.',
  account_exists: 'That Chalie already has an account, so there is nothing to create. Sign in to it instead.',
  invalid_account: 'Those account details were refused.',
};

const UNKNOWN = 'Something went wrong.';

const START_SENTENCES: Partial<Record<AppErrorKind, string>> = {
  install_failed:
    'Chalie did not start. The detail below says which command stopped it and where to read everything it printed.',
  not_ready: 'Chalie was started, but never began answering.',
};

export function asAppError(error: unknown): AppError | null {
  if (typeof error !== 'object' || error === null) return null;
  const kind = (error as { kind?: unknown }).kind;
  return typeof kind === 'string' && kind in SENTENCES ? (error as AppError) : null;
}

export function describeError(
  error: unknown,
  context: 'install' | 'start' = 'install',
): { text: string; detail: string } {
  const appError = asAppError(error);
  if (!appError) return { text: UNKNOWN, detail: String(error) };

  let text =
    (context === 'start' && START_SENTENCES[appError.kind]) || SENTENCES[appError.kind];
  if (appError.kind === 'rate_limited' && appError.retry_after_seconds != null) {
    text = `Too many login attempts. Try again in ${appError.retry_after_seconds} seconds.`;
  }
  const detail =
    appError.message ?? (appError.status === undefined ? '' : `HTTP ${appError.status}`);
  return { text, detail };
}

export function isKind(error: unknown, kind: AppErrorKind): boolean {
  return asAppError(error)?.kind === kind;
}
