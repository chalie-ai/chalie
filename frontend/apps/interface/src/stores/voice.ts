import { defineStore } from 'pinia';
import { ref } from 'vue';
import { Channel, invoke, isTauri } from '@tauri-apps/api/core';
import type { WakeLockHandle } from '@chalie/shared';
import { hasNativeFeature, webPlatformAdapter as adapter } from '@chalie/shared';
import { voice } from '../api/voice';
import { emit } from '../composables/useEventBus';
import { useSessionStore } from './session';

const POLL_INTERVAL_MS = 2000;
const MAX_POLL_MS = 60_000;

export const MAX_RECORD_MS = 10 * 60 * 1000;

export type RecorderState = 'idle' | 'recording' | 'uploading';

const NO_MIC_MESSAGE = 'No microphone found. Connect one and try again.';
const BLOCKED_MESSAGE =
  "Chalie isn't allowed to use the microphone. Turn it on in your system's privacy settings and try again.";
const BUSY_MESSAGE = 'The microphone is busy or not working. Check it and try again.';
const UNSUPPORTED_MESSAGE =
  "This browser won't let Chalie use the microphone here. Open Chalie over HTTPS or on this computer.";
const GENERIC_MESSAGE = 'Could not start recording.';

const CAPTURE_ERROR_MESSAGES: Record<string, string> = {
  NotFoundError: NO_MIC_MESSAGE,
  DevicesNotFoundError: NO_MIC_MESSAGE,
  OverconstrainedError: NO_MIC_MESSAGE,
  NotAllowedError: BLOCKED_MESSAGE,
  PermissionDeniedError: BLOCKED_MESSAGE,
  NotReadableError: BUSY_MESSAGE,
  TrackStartError: BUSY_MESSAGE,
  AbortError: BUSY_MESSAGE,
  NotSupportedError: UNSUPPORTED_MESSAGE,
};

const WAVEFORM_BARS = 40;

const NATIVE_START_ERROR_MESSAGES: Record<string, string> = {
  PERMISSION_DENIED:
    "Chalie isn't allowed to use the microphone or speech recognition. Turn them on in your device's settings and try again.",
  RECOGNIZER_UNAVAILABLE: "Dictation isn't available on this device right now. Try again in a moment.",
  LOCALE_UNSUPPORTED:
    "Dictation doesn't support your device's language. Switch the device language and try again.",
  AUDIO_UNAVAILABLE: "Chalie can't find a microphone. Connect one and try again.",
  START_FAILED: GENERIC_MESSAGE,
};

function supportsNativeDictation(): boolean {
  return hasNativeFeature('dictation') && isTauri();
}

export const useVoiceStore = defineStore('voice', () => {
  const available = ref(false);
  const loading = ref(true);

  const recorderState = ref<RecorderState>('idle');

  let _mediaRecorder: MediaRecorder | null = null;
  let _audioChunks: Blob[] = [];
  let _maxRecordTimer: ReturnType<typeof setTimeout> | null = null;
  let _wakeLock: WakeLockHandle | null = null;
  let _nativeSession = false;
  const dictating = ref(false);
  const liveText = ref('');
  const levels = ref<number[]>(Array.from({ length: WAVEFORM_BARS }, () => 0));

  async function checkAvailability(): Promise<void> {
    if (supportsNativeDictation()) {
      available.value = true;
      loading.value = false;
      return;
    }
    const deadline = Date.now() + MAX_POLL_MS;
    for (;;) {
      try {
        const data = await voice.health();
        if (data.status === 'ok') {
          available.value = true;
          loading.value = false;
          return;
        }
        if (data.status === 'unavailable') {
          available.value = false;
          loading.value = false;
          return;
        }
        if (Date.now() >= deadline) {
          available.value = false;
          loading.value = false;
          return;
        }
      } catch {
        available.value = false;
        loading.value = false;
        return;
      }
      await new Promise<void>((resolve) => setTimeout(resolve, POLL_INTERVAL_MS));
    }
  }

  async function toggleRecording(): Promise<void> {
    if (recorderState.value === 'recording') {
      if (_nativeSession) {
        await _stopNative();
      } else {
        await _stopAndUpload();
      }
      return;
    }
    if (recorderState.value !== 'idle') return;
    if (supportsNativeDictation()) {
      await _startNative();
      return;
    }
    await _startRecording();
  }

  async function _startRecording(): Promise<void> {
    const session = useSessionStore();
    let stream: MediaStream;
    try {
      stream = await adapter.getUserMedia({ audio: true });
    } catch (err: unknown) {
      const name = err instanceof DOMException ? err.name : '';
      session.errorMessage = CAPTURE_ERROR_MESSAGES[name] ?? GENERIC_MESSAGE;
      return;
    }

    session.errorMessage = null;
    _audioChunks = [];

    _mediaRecorder = new MediaRecorder(stream);
    _mediaRecorder.ondataavailable = (e: BlobEvent) => {
      if (e.data.size > 0) _audioChunks.push(e.data);
    };

    _mediaRecorder.start(250);
    recorderState.value = 'recording';

    _wakeLock = adapter.createWakeLock();
    void _wakeLock.acquire();

    _maxRecordTimer = setTimeout(() => {
      if (recorderState.value === 'recording') void _stopAndUpload();
    }, MAX_RECORD_MS);
  }

  async function _stopAndUpload(): Promise<void> {
    if (recorderState.value !== 'recording' || !_mediaRecorder) return;

    if (_maxRecordTimer !== null) {
      clearTimeout(_maxRecordTimer);
      _maxRecordTimer = null;
    }

    const recorder = _mediaRecorder;
    recorderState.value = 'uploading';
    void _wakeLock?.release();

    const chunks = await new Promise<Blob[]>((resolve) => {
      recorder.onstop = () => {
        recorder.stream.getTracks().forEach((t) => t.stop());
        setTimeout(() => resolve([..._audioChunks]), 100);
      };
      try {
        recorder.requestData();
      } catch (err) {
        console.debug('[voice] requestData unsupported:', err);
      }
      recorder.stop();
    });

    _mediaRecorder = null;

    if (chunks.length === 0) {
      recorderState.value = 'idle';
      return;
    }

    try {
      const mimeType = recorder.mimeType || 'audio/webm';
      const wav = await _convertToWav(chunks, mimeType);
      const text = await _transcribe(wav);
      if (text) {
        emit('chalie:voice-transcript', { text });
      }
    } catch (err: unknown) {
      console.error('[VoiceRecorder] STT error:', err);
      useSessionStore().errorMessage =
        err instanceof Error ? err.message : 'Transcription failed';
    } finally {
      recorderState.value = 'idle';
    }
  }

  async function _startNative(): Promise<void> {
    const session = useSessionStore();
    _nativeSession = true;
    recorderState.value = 'recording';
    liveText.value = '';
    levels.value = levels.value.map(() => 0);
    dictating.value = true;

    const channel = new Channel<{ text?: unknown; level?: unknown }>();
    channel.onmessage = (message: { text?: unknown; level?: unknown }): void => {
      if (typeof message.level === 'number') {
        levels.value = [...levels.value.slice(1), message.level];
      }
      if (typeof message.text === 'string') liveText.value = message.text;
    };

    try {
      await invoke('plugin:stt|start', { channel });
    } catch (err: unknown) {
      const code = typeof err === 'string' ? err : err instanceof Error ? err.message : '';
      session.errorMessage = NATIVE_START_ERROR_MESSAGES[code] ?? GENERIC_MESSAGE;
      _nativeSession = false;
      dictating.value = false;
      recorderState.value = 'idle';
      return;
    }

    if (!_nativeSession || recorderState.value !== 'recording') {
      void invoke('plugin:stt|stop').catch((err: unknown) => {
        console.debug('[voice] native stop after early cancel:', err);
      });
      dictating.value = false;
      recorderState.value = 'idle';
      return;
    }

    session.errorMessage = null;

    _wakeLock = adapter.createWakeLock();
    void _wakeLock.acquire();
  }

  async function _stopNative(): Promise<void> {
    if (!_nativeSession || recorderState.value !== 'recording') return;
    _nativeSession = false;

    recorderState.value = 'uploading';
    void _wakeLock?.release();

    let text = liveText.value;
    try {
      const result = await invoke<{ text?: unknown }>('plugin:stt|stop');
      if (typeof result?.text === 'string') text = result.text;
    } catch (err: unknown) {
      console.error('[VoiceRecorder] native STT stop error:', err);
      useSessionStore().errorMessage = 'Transcription failed';
    } finally {
      dictating.value = false;
      liveText.value = '';
      recorderState.value = 'idle';
    }
    if (text.trim()) emit('chalie:voice-transcript', { text: text.trim() });
  }

  async function _convertToWav(chunks: Blob[], mimeType: string): Promise<File> {
    const blob = new Blob(chunks, { type: mimeType });
    const arrayBuffer = await blob.arrayBuffer();
    const audioCtx = adapter.createAudioContext();
    const audioBuffer = await new Promise<AudioBuffer>((resolve, reject) => {
      Promise.resolve(audioCtx.decodeAudioData(arrayBuffer, resolve, reject)).catch(reject);
    });
    void audioCtx.close();
    return _audioBufferToWav(audioBuffer);
  }

  function _audioBufferToWav(audioBuffer: AudioBuffer): File {
    const numChannels = audioBuffer.numberOfChannels;
    const sampleRate = audioBuffer.sampleRate;
    const numSamples = audioBuffer.length;
    const dataLength = numSamples * numChannels * 2;
    const buffer = new ArrayBuffer(44 + dataLength);
    const view = new DataView(buffer);

    const writeStr = (offset: number, str: string): void => {
      for (let i = 0; i < str.length; i++) view.setUint8(offset + i, str.codePointAt(i) ?? 0);
    };

    writeStr(0, 'RIFF');
    view.setUint32(4, 36 + dataLength, true);
    writeStr(8, 'WAVE');
    writeStr(12, 'fmt ');
    view.setUint32(16, 16, true);
    view.setUint16(20, 1, true);
    view.setUint16(22, numChannels, true);
    view.setUint32(24, sampleRate, true);
    view.setUint32(28, sampleRate * numChannels * 2, true);
    view.setUint16(32, numChannels * 2, true);
    view.setUint16(34, 16, true);
    writeStr(36, 'data');
    view.setUint32(40, dataLength, true);

    const channels = Array.from<number, Float32Array>(
      { length: numChannels },
      (_, i) => audioBuffer.getChannelData(i),
    );
    let offset = 44;
    for (let i = 0; i < numSamples; i++) {
      for (let c = 0; c < numChannels; c++) {
        const s = Math.max(-1, Math.min(1, channels[c][i] ?? 0));
        view.setInt16(offset, s < 0 ? s * 0x8000 : s * 0x7fff, true);
        offset += 2;
      }
    }

    return new File([buffer], 'recording.wav', { type: 'audio/wav' });
  }

  async function _transcribe(file: File): Promise<string | null> {
    const resp = await voice.transcribe(file);

    if (!resp.ok) {
      const body = await resp.json().catch(() => ({})) as { error?: string };
      throw new Error(body.error ?? `STT error: ${resp.status}`);
    }

    const body = await resp.json() as { result?: { text?: string } };
    return body.result?.text ?? null;
  }

  function destroyRecorder(): void {
    if (_maxRecordTimer !== null) {
      clearTimeout(_maxRecordTimer);
      _maxRecordTimer = null;
    }
    if (_nativeSession) {
      _nativeSession = false;
      dictating.value = false;
      liveText.value = '';
      void invoke('plugin:stt|stop').catch((err: unknown) => {
        console.debug('[voice] native stop on destroy:', err);
      });
    }
    if (_mediaRecorder && _mediaRecorder.state !== 'inactive') {
      try {
        _mediaRecorder.stop();
      } catch (err) {
        console.debug('[voice] recorder.stop on destroy:', err);
      }
    }
    if (_mediaRecorder?.stream) {
      _mediaRecorder.stream.getTracks().forEach((t) => t.stop());
    }
    _mediaRecorder = null;
    recorderState.value = 'idle';
    void _wakeLock?.release();
  }

  return {
    available,
    loading,
    checkAvailability,
    recorderState,
    dictating,
    liveText,
    levels,
    toggleRecording,
    destroyRecorder,
    MAX_RECORD_MS,
  };
});
