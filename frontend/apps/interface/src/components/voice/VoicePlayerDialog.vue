<template>
  <dialog ref="dialogEl" class="voice-player">
    <LoadingSkeleton
      v-if="uiState === 'loading'"
      class="voice-player__loading"
      :rows="1"
      label="Loading audio"
    />

    <div
      v-if="errorMsg"
      class="voice-player__error"
      role="button"
      tabindex="0"
      title="Dismiss"
      @click="_close"
      @keydown.enter="_close"
    >
      <span class="voice-player__error__msg">{{ errorMsg }}</span>
      <button
        class="voice-player__btn voice-player__btn--close"
        aria-label="Close player"
        @click.stop="_close"
      >
        <Icon name="x" :size="16" />
      </button>
    </div>

    <div v-show="uiState !== 'loading' && !errorMsg" class="voice-player__controls">
      <button
        ref="playBtnEl"
        class="voice-player__btn voice-player__btn--play"
        :aria-label="isPlaying ? 'Pause' : 'Play'"
        @click="_togglePlayPause"
      >
        <Icon v-if="isPlaying" name="pause" :size="16" />
        <Icon v-else name="play" :size="16" />
      </button>

      <input
        ref="progressEl"
        class="voice-player__progress"
        type="range"
        :min="0"
        :max="duration"
        :value="progressValue"
        step="0.01"
        aria-label="Playback position"
        @input="_onScrub"
      />

      <span class="voice-player__time">{{ timeLabel }}</span>

      <button
        ref="closeBtnEl"
        class="voice-player__btn voice-player__btn--close"
        aria-label="Close player"
        @click="_close"
      >
        <Icon name="x" :size="16" />
      </button>
    </div>
  </dialog>
</template>

<script setup lang="ts">
import { Icon } from '@chalie/shared';

import { onBeforeUnmount, onMounted, ref } from 'vue';
import type { WakeLockHandle } from '@chalie/shared';
import { webPlatformAdapter, LoadingSkeleton } from '@chalie/shared';
import { on } from '../../composables/useEventBus';
import { voice } from '../../api/voice';

const props = withDefaults(defineProps<{ dockScope?: number | null }>(), {
  dockScope: null,
});

const dialogEl = ref<HTMLDialogElement | null>(null);
const playBtnEl = ref<HTMLButtonElement | null>(null);
const progressEl = ref<HTMLInputElement | null>(null);

const uiState = ref<'idle' | 'loading'>('idle');
const errorMsg = ref<string | null>(null);
const isPlaying = ref(false);
const duration = ref(0);
const progressValue = ref(0);
const timeLabel = ref('0:00 / 0:00');

let _openGeneration = 0;
let _fetchAbort: AbortController | null = null;

let _audioCtx: AudioContext | null = null;

let _ctxStateUnbind: (() => void) | null = null;

let _buffer: AudioBuffer | null = null;
let _currentSource: AudioBufferSourceNode | null = null;
let _sourceStartCtxTime = 0;
let _sourceStartOffset = 0;
let _paused = false;
let _pausedOffset = 0;
let _progressTimer: ReturnType<typeof setInterval> | null = null;
let _wakeLock: WakeLockHandle | null = null;

let _boundKeydown: ((e: KeyboardEvent) => void) | null = null;

let _unsubSpeak: (() => void) | null = null;

onMounted(() => {
  _unsubSpeak = on('chalie:speak-message', ({ transcriptId, dockScope }) => {
    if (dockScope !== props.dockScope) {
      _close();
      return;
    }
    void _open(transcriptId);
  });
});

onBeforeUnmount(() => {
  _unsubSpeak?.();
  _close();
  _unbindKeyboard();
});

function _ensureContext(): AudioContext {
  if (_audioCtx) return _audioCtx;
  const ctx = webPlatformAdapter.createAudioContext();
  _audioCtx = ctx;
  const listener = (): void => _onCtxStateChange();
  ctx.addEventListener('statechange', listener);
  _ctxStateUnbind = () => ctx.removeEventListener('statechange', listener);
  return ctx;
}

function _dropContext(): void {
  _ctxStateUnbind?.();
  _ctxStateUnbind = null;
  void _audioCtx?.close().catch(() => {});
  _audioCtx = null;
}

async function _resumeContext(ctx: AudioContext): Promise<boolean> {
  if ((ctx.state as string) === 'running') return true;
  try {
    await ctx.resume();
  } catch (err) {
    console.debug('[VoicePlayer] resume failed:', err);
  }
  return (ctx.state as string) === 'running';
}

async function _revivedContext(): Promise<AudioContext | null> {
  const ctx = _ensureContext();
  if (await _resumeContext(ctx)) return ctx;
  _dropContext();
  const fresh = _ensureContext();
  return (await _resumeContext(fresh)) ? fresh : null;
}

function _onCtxStateChange(): void {
  if (_audioCtx && (_audioCtx.state as string) !== 'running' && isPlaying.value) {
    _pausedOffset = _currentPosition();
    _stopCurrentSource();
    _paused = true;
    isPlaying.value = false;
    _stopProgressTimer();
  }
}

async function _open(transcriptId: number): Promise<void> {
  _openGeneration += 1;
  const gen = _openGeneration;

  _fetchAbort?.abort();
  _fetchAbort = new AbortController();

  _resetPlayback();

  _dropContext();
  _ensureContext();
  void _revivedContext();

  _showDialog();
  uiState.value = 'loading';
  errorMsg.value = null;
  _bindKeyboard();

  try {
    const resp = await voice.transcript(transcriptId, _fetchAbort.signal);
    if (gen !== _openGeneration || !resp) return;
    if (!resp.ok) throw new Error('Speech is not available for this message');

    const arrayBuf = await resp.arrayBuffer();
    if (gen !== _openGeneration) return;

    const buffer = await _decodeAudio(arrayBuf);
    if (gen !== _openGeneration) return;

    _buffer = buffer;
    uiState.value = 'idle';
    duration.value = buffer.duration || 0;
    progressValue.value = 0;
    void _playBufferFrom(buffer, 0);
  } catch (err: unknown) {
    if ((err as { name?: string }).name === 'AbortError') return;
    if (gen !== _openGeneration) return;
    uiState.value = 'idle';
    errorMsg.value = err instanceof Error ? err.message : 'Could not play this message';
    console.error('[VoicePlayer] transcript error:', err);
  }
}

function _decodeAudio(arrayBuffer: ArrayBuffer): Promise<AudioBuffer> {
  return new Promise<AudioBuffer>((resolve, reject) => {
    if (!_audioCtx) {
      reject(new Error('AudioContext gone'));
      return;
    }
    Promise.resolve(_audioCtx.decodeAudioData(arrayBuffer, resolve, reject)).catch(reject);
  });
}

function _close(): void {
  _openGeneration += 1;
  _fetchAbort?.abort();
  _resetPlayback();
  _dropContext();
  const d = dialogEl.value;
  if (d?.open) d.close();
  _unbindKeyboard();
}

function _resetPlayback(): void {
  _stopCurrentSource();
  _stopProgressTimer();
  _buffer = null;
  _sourceStartCtxTime = 0;
  _sourceStartOffset = 0;
  _paused = false;
  _pausedOffset = 0;
  isPlaying.value = false;
  uiState.value = 'idle';
  duration.value = 0;
  progressValue.value = 0;
  timeLabel.value = '0:00 / 0:00';
  void _wakeLock?.release();
}

async function _playBufferFrom(buffer: AudioBuffer, offset: number): Promise<void> {
  const ctx = await _revivedContext();
  if (!ctx) {
    isPlaying.value = false;
    _stopProgressTimer();
    errorMsg.value = 'Audio is blocked — tap the speaker again';
    return;
  }

  const source = ctx.createBufferSource();
  source.buffer = buffer;
  source.connect(ctx.destination);

  source.onended = () => {
    if (source !== _currentSource) return;
    _currentSource = null;
    if (_paused) return;
    isPlaying.value = false;
    _stopProgressTimer();
    progressValue.value = buffer.duration || 0;
    void _wakeLock?.release();
  };

  try {
    source.start(0, offset);
  } catch (err) {
    console.error('[VoicePlayer] source.start failed:', err);
    errorMsg.value = 'Playback error';
    return;
  }

  _currentSource = source;
  _sourceStartCtxTime = ctx.currentTime;
  _sourceStartOffset = offset;
  _paused = false;
  isPlaying.value = true;
  _startProgressTimer();

  if (!_wakeLock) _wakeLock = webPlatformAdapter.createWakeLock();
  void _wakeLock.acquire();
}

function _stopCurrentSource(): void {
  if (!_currentSource) return;
  _currentSource.onended = null;
  try {
    _currentSource.stop();
  } catch {}
  try {
    _currentSource.disconnect();
  } catch {}
  _currentSource = null;
}

function _currentPosition(): number {
  if (_paused) return _pausedOffset;
  if (!_currentSource || !_audioCtx) return 0;
  return _sourceStartOffset + (_audioCtx.currentTime - _sourceStartCtxTime);
}

function _togglePlayPause(): void {
  if (!_audioCtx || !_buffer) return;
  if (_paused) {
    void _playBufferFrom(_buffer, _pausedOffset);
    return;
  }
  if (!_currentSource) {
    void _playBufferFrom(_buffer, 0);
    return;
  }
  _pausedOffset = _currentPosition();
  _stopCurrentSource();
  _paused = true;
  isPlaying.value = false;
  _stopProgressTimer();
  void _wakeLock?.release();
}

function _onScrub(e: Event): void {
  if (!_buffer) return;
  const offset = Number.parseFloat((e.target as HTMLInputElement).value) || 0;
  _stopCurrentSource();
  void _playBufferFrom(_buffer, offset);
}

function _startProgressTimer(): void {
  _stopProgressTimer();
  _progressTimer = setInterval(() => _updateProgress(), 200);
}

function _stopProgressTimer(): void {
  if (_progressTimer !== null) {
    clearInterval(_progressTimer);
    _progressTimer = null;
  }
}

function _updateProgress(): void {
  const buf = _buffer;
  if (!buf) return;
  const cur = _currentPosition();
  const dur = buf.duration || 0;
  if (!Number.isNaN(dur)) {
    progressValue.value = Math.min(cur, dur);
  }
  timeLabel.value = `${_fmt(cur)} / ${_fmt(dur)}`;
}

function _fmt(s: number): string {
  if (Number.isNaN(s) || !Number.isFinite(s)) return '0:00';
  const m = Math.floor(s / 60);
  const sec = String(Math.floor(s % 60)).padStart(2, '0');
  return `${m}:${sec}`;
}

function _showDialog(): void {
  const d = dialogEl.value;
  if (d && !d.open) d.show();
}

function _bindKeyboard(): void {
  _unbindKeyboard();
  _boundKeydown = (e: KeyboardEvent) => {
    const d = dialogEl.value;
    if (!d?.open) return;
    if (e.key === 'Escape') {
      _close();
      return;
    }
    const t = e.target as HTMLElement | null;
    const editable =
      t !== null && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable);
    if (editable) return;
    if (e.key === ' ' || e.key === 'Space') {
      e.preventDefault();
      _togglePlayPause();
    }
  };
  document.addEventListener('keydown', _boundKeydown);
}

function _unbindKeyboard(): void {
  if (_boundKeydown) {
    document.removeEventListener('keydown', _boundKeydown);
    _boundKeydown = null;
  }
}
</script>

<style scoped lang="scss">
.voice-player {
  position: static;
  inset: auto;
  width: calc(var(--dock-width) - 4px);
  height: auto;
  max-width: none;
  max-height: none;
  margin: 0 auto var(--space-sm);
  padding: 0;
  border: 0;
  outline: none;
  background: var(--surface);
  color: var(--text);
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.voice-player:not([open]) {
  display: none;
}

.voice-player__loading {
  justify-content: center;
  min-height: 2rem;
}

.voice-player__error {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  color: var(--deny-text);
  font-size: var(--fs-body);
  margin: 0;
  width: 100%;
  max-width: 22rem;
  cursor: pointer;
}

.voice-player__error__msg {
  flex: 1;
  min-width: 0;
}

.voice-player__controls {
  display: flex;
  align-items: center;
  gap: 0.375rem;
  width: 100%;
}

.voice-player__btn {
  display: flex;
  align-items: center;
  justify-content: center;
  background: transparent;
  cursor: pointer;
  color: var(--text);
  padding: 0.25rem;
  flex-shrink: 0;

  &:hover {
    color: var(--text);
  }

  &:active {
    translate: 0 1px;
  }

  &--play {
    width: 2.25rem;
    height: 2.25rem;
    background: var(--pink);
    color: var(--on-pink);

    &:hover {
      background: var(--text);
      color: var(--bg);
    }
  }

  &--close {
    color: var(--muted);
    margin-left: 0.25rem;
  }
}

.voice-player__progress {
  flex: 1;
  min-width: 0;
  accent-color: var(--pink);
  height: 4px;
  cursor: pointer;
}

.voice-player__time {
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  color: var(--muted);
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
  flex-shrink: 0;
}
</style>
