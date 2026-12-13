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

    <audio
      ref="audioEl"
      class="voice-player__audio"
      playsinline
      preload="auto"
      @play="_onPlay"
      @pause="_onPause"
      @ended="_onEnded"
      @timeupdate="_updateProgress"
      @durationchange="_syncDuration"
      @error="_onError"
    ></audio>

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
const audioEl = ref<HTMLAudioElement | null>(null);

const uiState = ref<'idle' | 'loading'>('idle');
const errorMsg = ref<string | null>(null);
const isPlaying = ref(false);
const duration = ref(0);
const progressValue = ref(0);
const timeLabel = ref('0:00 / 0:00');

let _openGeneration = 0;
let _fetchAbort: AbortController | null = null;

let _audioUrl: string | null = null;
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

async function _open(transcriptId: number): Promise<void> {
  _openGeneration += 1;
  const gen = _openGeneration;

  _fetchAbort?.abort();
  _fetchAbort = new AbortController();

  _revokeUrl();
  _resetPlayback();

  _showDialog();
  uiState.value = 'loading';
  errorMsg.value = null;
  _bindKeyboard();

  try {
    const resp = await voice.transcript(transcriptId, _fetchAbort.signal);
    if (gen !== _openGeneration || !resp) return;
    if (!resp.ok) throw new Error('Speech is not available for this message');

    const blob = new Blob([await resp.arrayBuffer()], { type: 'audio/mpeg' });
    if (gen !== _openGeneration) return;

    _revokeUrl();
    const el = audioEl.value;
    if (!el) return;
    _audioUrl = URL.createObjectURL(blob);
    el.src = _audioUrl;
    uiState.value = 'idle';
    progressValue.value = 0;
    _setupMediaSession();
    void _play();
  } catch (err: unknown) {
    if ((err as { name?: string }).name === 'AbortError') return;
    if (gen !== _openGeneration) return;
    uiState.value = 'idle';
    errorMsg.value = err instanceof Error ? err.message : 'Could not play this message';
    console.error('[VoicePlayer] transcript error:', err);
  }
}

function _close(): void {
  _openGeneration += 1;
  _fetchAbort?.abort();
  _revokeUrl();
  _resetPlayback();
  _clearMediaSession();
  const d = dialogEl.value;
  if (d?.open) d.close();
  _unbindKeyboard();
}

function _revokeUrl(): void {
  if (_audioUrl === null) return;
  URL.revokeObjectURL(_audioUrl);
  _audioUrl = null;
}

function _resetPlayback(): void {
  const el = audioEl.value;
  if (el) {
    el.pause();
    el.removeAttribute('src');
    el.load();
  }
  isPlaying.value = false;
  uiState.value = 'idle';
  duration.value = 0;
  progressValue.value = 0;
  timeLabel.value = '0:00 / 0:00';
  void _wakeLock?.release();
}

async function _play(): Promise<void> {
  const el = audioEl.value;
  if (!el || _audioUrl === null) return;
  try {
    await el.play();
  } catch (err: unknown) {
    console.error('[VoicePlayer] play() failed:', err);
    isPlaying.value = false;
    errorMsg.value = 'Audio is blocked — tap the speaker again';
  }
}

function _pause(): void {
  if (_audioUrl === null) return;
  audioEl.value?.pause();
}

function _onPlay(): void {
  if (_audioUrl === null) return;
  isPlaying.value = true;
  _updateProgress();
  if (!_wakeLock) _wakeLock = webPlatformAdapter.createWakeLock();
  void _wakeLock.acquire();
  _setMediaSessionState('playing');
}

function _onPause(): void {
  if (_audioUrl === null) return;
  isPlaying.value = false;
  _updateProgress();
  void _wakeLock?.release();
  _setMediaSessionState('paused');
}

function _onEnded(): void {
  if (_audioUrl === null) return;
  isPlaying.value = false;
  progressValue.value = duration.value;
  timeLabel.value = `${_fmt(duration.value)} / ${_fmt(duration.value)}`;
  void _wakeLock?.release();
  _setMediaSessionState('none');
}

function _onError(): void {
  const el = audioEl.value;
  if (!el || _audioUrl === null || el.currentSrc !== _audioUrl) return;
  console.error('[VoicePlayer] playback error:', el.error);
  errorMsg.value = 'Playback error';
  _revokeUrl();
}

function _togglePlayPause(): void {
  const el = audioEl.value;
  if (!el || _audioUrl === null) return;
  if (el.paused) void _play();
  else _pause();
}

function _onScrub(e: Event): void {
  const el = audioEl.value;
  if (!el || _audioUrl === null) return;
  el.currentTime = Number.parseFloat((e.target as HTMLInputElement).value) || 0;
  _updateProgress();
  if (el.paused) void _play();
}

function _syncDuration(): void {
  const d = audioEl.value?.duration ?? 0;
  duration.value = Number.isFinite(d) ? d : 0;
}

function _updateProgress(): void {
  const el = audioEl.value;
  if (!el || _audioUrl === null) return;
  _syncDuration();
  const dur = duration.value;
  const cur = el.currentTime || 0;
  progressValue.value = Math.min(cur, dur);
  timeLabel.value = `${_fmt(cur)} / ${_fmt(dur)}`;
}

function _setMediaSessionState(state: MediaSessionPlaybackState): void {
  if (!('mediaSession' in navigator)) return;
  navigator.mediaSession.playbackState = state;
}

function _setupMediaSession(): void {
  if (!('mediaSession' in navigator)) return;
  try {
    navigator.mediaSession.metadata = new MediaMetadata({ title: 'Chalie', artist: 'Chalie' });
    navigator.mediaSession.setActionHandler('play', () => void _play());
    navigator.mediaSession.setActionHandler('pause', () => _pause());
    navigator.mediaSession.setActionHandler('stop', () => _close());
    navigator.mediaSession.setActionHandler('seekto', (details) => {
      const el = audioEl.value;
      if (!el || _audioUrl === null || typeof details.seekTime !== 'number') return;
      el.currentTime = details.seekTime;
      _updateProgress();
    });
  } catch (err: unknown) {
    console.debug('[VoicePlayer] media session unavailable:', err);
  }
}

function _clearMediaSession(): void {
  if (!('mediaSession' in navigator)) return;
  try {
    navigator.mediaSession.metadata = null;
    navigator.mediaSession.setActionHandler('play', null);
    navigator.mediaSession.setActionHandler('pause', null);
    navigator.mediaSession.setActionHandler('stop', null);
    navigator.mediaSession.setActionHandler('seekto', null);
    _setMediaSessionState('none');
  } catch (err: unknown) {
    console.debug('[VoicePlayer] media session teardown failed:', err);
  }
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

.voice-player__audio {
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
