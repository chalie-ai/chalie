import { auth } from '../api/auth';
import type { AuthorizeParams } from '../api/auth';

export type AppAuthParams = AuthorizeParams;

export function appAuthParams(search: string = window.location.search): AppAuthParams | null {
  const params = new URLSearchParams(search);
  if (params.get('response_type') !== 'code') return null;
  const redirectUri = params.get('redirect_uri');
  const state = params.get('state');
  const codeChallenge = params.get('code_challenge');
  const method = params.get('code_challenge_method');
  if (!redirectUri || !state || !codeChallenge || !method) return null;
  return {
    redirect_uri: redirectUri,
    state,
    code_challenge: codeChallenge,
    code_challenge_method: method,
  };
}

export async function handoffToApp(params: AppAuthParams): Promise<void> {
  const result = await auth.authorizeApp(params);
  window.location.replace(result.redirect);
}