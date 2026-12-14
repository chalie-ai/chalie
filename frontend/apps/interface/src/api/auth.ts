import { api, AuthError, HttpError, saveTokens } from '@chalie/shared';
import type { TokenResponse } from '@chalie/shared';

export interface AuthorizeParams {
  redirect_uri: string;
  state: string;
  code_challenge: string;
  code_challenge_method: string;
}

export interface AuthorizeResult {
  redirect: string;
}

const NO_REDIRECT = { redirectOnAuthError: false } as const;

export const auth = {
  async login(username: string, password: string): Promise<TokenResponse> {
    const resp = await api.post<TokenResponse>(
      '/api/auth/login',
      { username, password },
      NO_REDIRECT,
    );
    saveTokens(resp);
    return resp;
  },

  async register(username: string, password: string): Promise<TokenResponse> {
    const resp = await api.post<TokenResponse>(
      '/api/auth/register',
      { username, password },
      NO_REDIRECT,
    );
    saveTokens(resp);
    return resp;
  },

  authorizeApp(params: AuthorizeParams): Promise<AuthorizeResult> {
    return api.post<AuthorizeResult>('/api/auth/authorize', params, NO_REDIRECT);
  },
};

export { AuthError, HttpError };