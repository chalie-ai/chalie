import { api, authedFetch, getHost } from '@chalie/shared';

export interface VoiceHealth {
  status: 'ok' | 'loading' | 'unavailable';
  reason?: string;
  missing?: string[];
  hint?: string;
}

interface SingleEnvelope<T> {
  success: boolean;
  result: T;
}

export const voice = {
  async health(): Promise<VoiceHealth> {
    const body = await api.get<SingleEnvelope<VoiceHealth>>(
      '/api/voice/health',
      { redirectOnAuthError: false },
    );
    return body.result;
  },

  transcribe(file: File): Promise<Response> {
    const formData = new FormData();
    formData.append('file', file, 'recording.wav');
    return authedFetch(`${getHost().replace(/\/$/, '')}/api/voice/transcribe`, {
      method: 'POST',
      body: formData,
    });
  },

  transcript(transcriptId: number, signal?: AbortSignal): Promise<Response> {
    return authedFetch(`${getHost().replace(/\/$/, '')}/api/voice/transcript/${transcriptId}`, {
      method: 'GET',
      signal,
    });
  },
};