
export type AppErrorKind =
  | 'invalid_address'
  | 'unreachable'
  | 'not_chalie'
  | 'sign_in_cancelled'
  | 'sign_in_failed'
  | 'server_failed'
  | 'config'
  | 'webview'
  | 'install_failed'
  | 'install_running'
  | 'already_running'
  | 'not_ready';

export interface AppError {
  kind: AppErrorKind;
  message?: string;
  status?: number;
}

const SENTENCES: Record<AppErrorKind, string> = {
  invalid_address: 'That is not a Chalie address. Enter a host name or IP address, with a port only if you changed it, and no path.',
  unreachable: "Can't reach Chalie at that address. Check that it's switched on and the address is right.",
  not_chalie: 'Something answered, but it is not a Chalie server.',
  sign_in_cancelled: 'Sign-in was cancelled.',
  sign_in_failed: 'The sign-in did not finish.',
  server_failed: 'Chalie answered with an error of its own.',
  config: "The app's settings file could not be read or written.",
  webview: 'The window would not take the session, so the Chalie interface was not opened.',
  install_failed: 'The install did not finish. The detail below says which command stopped it and where to read everything it printed.',
  install_running: 'An install is already running. Wait for it to finish.',
  already_running: 'Chalie is already running on this computer on a different port. Choose it from the list instead.',
  not_ready: 'Chalie was installed and started, but never began answering.',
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

  const text =
    (context === 'start' && START_SENTENCES[appError.kind]) || SENTENCES[appError.kind];
  const detail =
    appError.message ?? (appError.status === undefined ? '' : `HTTP ${appError.status}`);
  return { text, detail };
}

export function isKind(error: unknown, kind: AppErrorKind): boolean {
  return asAppError(error)?.kind === kind;
}
