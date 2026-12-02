<template>
  <!-- Non-modal: opened with show(), never showModal(). A row of the input dock. -->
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
        <X :size="16" />
      </button>
    </div>

    <div v-show="uiState !== 'loading' && !errorMsg" class="voice-player__controls">
      <button
        ref="playBtnEl"
        class="voice-player__btn voice-player__btn--play"
        :aria-label="isPlaying ? 'Pause' : 'Play'"
        @click="_togglePlayPause"
      >
        <Pause v-if="isPlaying" :size="16" />
        <Play v-else :size="16" />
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
        <X :size="16" />
      </button>
    </div>
  </dialog>
</template>

<script setup lang="ts">
/**
 * VoicePlayerDialog — non-modal TTS player row, mounted inside an InputDock.
 *
 * Every dock mounts one (the main composer's and an open thread's reply dock
 * coexist), and only the one whose `dockScope` matches the scope the speaker
 * button was pressed in reacts: the main feed carries no `data-dock-scope`
 * (null), a thread panel's rows carry its thread id — the same value the
 * panel's dock is mounted with as `turnId`.
 *
 * Player state is kept in local refs (not the Pinia voice store) because the
 * row is self-contained — it only talks to itself and the event bus.
 */

import { onBeforeUnmount, onMounted, ref } from 'vue';
import { Pause, Play, X } from '@lucide/vue';
import type { WakeLockHandle } from '@chalie/shared';
import { webPlatformAdapter, LoadingSkeleton } from '@chalie/shared';
import { on } from '../../composables/useEventBus';
import { voice } from '../../api/voice';

/**
 * `dockScope` is this dock's lane: the InputDock passes its `turnId` — the
 * thread id of an in-panel reply dock, null for the main composer — which is
 * exactly what the row's `data-dock-scope` resolves to.
 */
const props = withDefaults(defineProps<{ dockScope?: number | null }>(), {
  dockScope: null,
});

const dialogEl = ref<HTMLDialogElement | null>(null);
const playBtnEl = ref<HTMLButtonElement | null>(null);
const progressEl = ref<HTMLInputElement | null>(null);

/** 'idle' = controls visible, 'loading' = skeleton visible */
const uiState = ref<'idle' | 'loading'>('idle');
const errorMsg = ref<string | null>(null);
const isPlaying = ref(false);
const duration = ref(0);
const progressValue = ref(0);
const timeLabel = ref('0:00 / 0:00');

// Generation counter: bumped on every open()/close() so stale fetches from
// superseded sessions are discarded.
let _openGeneration = 0;
let _fetchAbort: AbortController | null = null;

// AudioContext — created lazily on first open, reused thereafter.
let _audioCtx: AudioContext | null = null;

// Removal closure for the statechange listener on _audioCtx.
let _ctxStateUnbind: (() => void) | null = null;

let _buffer: AudioBuffer | null = null;
let _currentSource: AudioBufferSourceNode | null = null;
let _sourceStartCtxTime = 0;
let _sourceStartOffset = 0;
let _paused = false;
let _pausedOffset = 0;
let _progressTimer: ReturnType<typeof setInterval> | null = null;
let _wakeLock: WakeLockHandle | null = null;

// Held for add/removeEventListener symmetry.
let _boundKeydown: ((e: KeyboardEvent) => void) | null = null;

let _unsubSpeak: (() => void) | null = null;

onMounted(() => {
  _unsubSpeak = on('chalie:speak-message', ({ transcriptId, dockScope }) => {
    // Only the dock the play was started in shows the player: the event carries
    // the row's `data-dock-scope`, this instance carries its own. A play started
    // elsewhere stops this one, so only one plays at a time.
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
  _ctxStateUnbind?.();
  _ctxStateUnbind = null;
  _unbindKeyboard();
});

/**
 * Returns the shared AudioContext, creating it when missing. On creation a
 * 'statechange' listener is attached (removal closure stored in
 * _ctxStateUnbind) so an OS audio-session loss mid-playback — e.g. the screen
 * locking — is noticed and can be recovered from.
 */
function _ensureContext(): AudioContext {
  if (_audioCtx) return _audioCtx;
  const ctx = webPlatformAdapter.createAudioContext();
  _audioCtx = ctx;
  const listener = (): void => _onCtxStateChange();
  ctx.addEventListener('statechange', listener);
  _ctxStateUnbind = () => ctx.removeEventListener('statechange', listener);
  return ctx;
}

/** Resume a context in any non-running state ('suspended', 'interrupted', …). */
async function _resumeContext(ctx: AudioContext): Promise<boolean> {
  if ((ctx.state as string) === 'running') return true;
  try {
    await ctx.resume();
  } catch (err) {
    console.debug('[VoicePlayer] resume failed:', err);
  }
  return (ctx.state as string) === 'running';
}

/**
 * Return a playable (running) context. When the current session is
 * unrecoverable (e.g. the OS took it while the screen was locked), tear it
 * down and build a fresh one; otherwise return null.
 */
async function _revivedContext(): Promise<AudioContext | null> {
  const ctx = _ensureContext();
  if (await _resumeContext(ctx)) return ctx;
  // Session is unrecoverable — tear it down and build a fresh one.
  _ctxStateUnbind?.();
  _ctxStateUnbind = null;
  void ctx.close().catch(() => {});
  _audioCtx = null;
  const fresh = _ensureContext();
  return (await _resumeContext(fresh)) ? fresh : null;
}

/** The OS took the audio session mid-playback (e.g. the screen locked). */
function _onCtxStateChange(): void {
  if (_audioCtx && (_audioCtx.state as string) !== 'running' && isPlaying.value) {
    // Park playback honestly so the next tap resumes from where it stopped.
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

  // Abort any in-flight fetch from a previous session.
  _fetchAbort?.abort();
  _fetchAbort = new AbortController();

  _resetPlayback();

  // The resume call must be reached synchronously from the click so the
  // user gesture is preserved (mobile browsers gate audio on gestures).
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

/** Promise wrapper around AudioContext.decodeAudioData (callback form for iOS compat;
 *  newer engines also return a promise that rejects alongside `reject`, so it is
 *  routed there rather than left unhandled). */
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
  _openGeneration += 1; // discard any in-flight fetch
  _fetchAbort?.abort();
  _resetPlayback();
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
    // Showing an error hides the controls, so point at the speaker button on
    // the message rather than the play button the user can no longer see.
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
    // Natural end-of-playback: stop the timer, leave the buffer so the user
    // can press play to restart from the beginning.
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
  } catch {
    /* ignore */
  }
  try {
    _currentSource.disconnect();
  } catch {
    /* ignore */
  }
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
    // Finished — clicking play restarts from the beginning.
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
  if (d && !d.open) d.show(); // non-modal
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
/* A row of the input dock, stacked above the compose row. Its box matches
   .input-dock__outer's — same dock width, auto-centred — less the 2px padding
   of .input-dock__inner, so its edges are the mic button's left edge and the
   send button's right edge. */
.voice-player {
  // A dialog's UA sheet gives it position:absolute with insets, fit-content
  // sizing, a border and a 1em padding — none of which belong in a flow row.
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

/* Our `display: flex` overrides the UA `dialog:not([open]){display:none}` rule,
   so a closed player would still hold its row in the dock. Re-gate on `open`. */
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
