<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';

import ChalieMark from '../../frontend/packages/shared/src/ui/ChalieMark.vue';

import {
  autoConnect,
  discoverServers,
  enterWithoutCredentials,
  getSetupState,
  onInstallPhase,
  openServer,
  serverUpdateStatus,
  updateServer,
} from './wizard/api';
import type {
  DiscoveredServer,
  InstallPhase,
  ServerUpdateStatus,
  UnlistenFn,
} from './wizard/api';
import { describeError } from './wizard/errors';
import CreateAccount from './wizard/CreateAccount.vue';
import CredentialsForm from './wizard/CredentialsForm.vue';
import FoundServers from './wizard/FoundServers.vue';
import InstallLocal from './wizard/InstallLocal.vue';
import Message from './wizard/Message.vue';
import NoServers from './wizard/NoServers.vue';
import ServerForm from './wizard/ServerForm.vue';

type Step =
  | 'loading'
  | 'connecting'
  | 'searching'
  | 'found'
  | 'none'
  | 'server'
  | 'credentials'
  | 'account'
  | 'install'
  | 'server-update';

const ALREADY_INSTALLED =
  'Chalie is already installed and running on this Mac, so there is nothing to install. ' +
  'Sign in to it.';

const NO_ACCOUNT_YET = 'This Chalie has no account yet. Create one.';

const NATIVE_START_TEXT: Partial<Record<InstallPhase, string>> = {
  starting: 'Starting Chalie on this Mac…',
  waiting: 'Waiting for Chalie to answer…',
};

const CHANGE_SERVER = 'change-server';

const SERVER_UPDATE = 'server-update';

const CANNOT_SELF_UPDATE =
  "This server can't update itself. On the computer running Chalie, run:";

const CONNECTING_CARD_DELAY = 1500;

const FIRST_SCREENS: Step[] = ['found', 'none', 'server', 'install'];

const changingServer = new URLSearchParams(window.location.search).has(CHANGE_SERVER);

const showingServerUpdate = new URLSearchParams(window.location.search).has(SERVER_UPDATE);

const step = ref<Step>('loading');
const savedServer = ref('');
const address = ref('');
const localAddress = ref('');
const canInstall = ref(false);
const servers = ref<DiscoveredServer[]>([]);
const username = ref('');
const notice = ref('');
const failure = ref<{ text: string; detail: string } | null>(null);
const nativeStartPhase = ref<InstallPhase | null>(null);
const retry = ref<() => void>(() => {});
const connectingCardShown = ref(true);
const serverUpdate = ref<ServerUpdateStatus | null>(null);
const updating = ref(false);
const cannotSelfUpdate = ref(false);

let connectingCardTimer: ReturnType<typeof setTimeout> | undefined;

const connectingLead = computed(
  () =>
    (nativeStartPhase.value && NATIVE_START_TEXT[nativeStartPhase.value]) ||
    `Connecting to ${address.value}…`,
);

const canReturnToSaved = computed(
  () => changingServer && savedServer.value !== '' && FIRST_SCREENS.includes(step.value),
);

let current = 0;

function begin(next: Step): number {
  current += 1;
  stopConnectingCardTimer();
  connectingCardShown.value = true;
  step.value = next;
  failure.value = null;
  return current;
}

function stopConnectingCardTimer(): void {
  if (connectingCardTimer === undefined) return;
  clearTimeout(connectingCardTimer);
  connectingCardTimer = undefined;
}

function holdConnectingCard(): void {
  stopConnectingCardTimer();
  connectingCardShown.value = false;
  connectingCardTimer = setTimeout(() => {
    connectingCardTimer = undefined;
    connectingCardShown.value = true;
  }, CONNECTING_CARD_DELAY);
}

onMounted(showingServerUpdate ? showServerUpdate : start);

async function start(): Promise<void> {
  const token = begin('loading');
  try {
    const setup = await getSetupState();
    if (token !== current) return;
    localAddress.value = setup.local ?? '';
    canInstall.value = setup.can_install;
    savedServer.value = setup.server ?? '';
    if (setup.server == null || changingServer) {
      await search();
      return;
    }
    address.value = setup.server;
    await resume();
  } catch (error) {
    if (token !== current) return;
    failure.value = describeError(error);
    step.value = 'none';
  }
}

async function showServerUpdate(): Promise<void> {
  const token = begin('server-update');
  retry.value = () => void showServerUpdate();
  updating.value = false;
  cannotSelfUpdate.value = false;
  try {
    const status = await serverUpdateStatus();
    if (token !== current) return;
    if (!status.below_minimum) {
      await openServer();
      return;
    }
    serverUpdate.value = status;
  } catch (error) {
    if (token !== current) return;
    failure.value = describeError(error);
  }
}

async function update(): Promise<void> {
  if (updating.value) return;
  const token = current;
  updating.value = true;
  cannotSelfUpdate.value = false;
  failure.value = null;
  retry.value = () => void update();
  try {
    const started = await updateServer();
    if (token !== current) return;
    if (!started.started) {
      cannotSelfUpdate.value = true;
      return;
    }
    const status = await serverUpdateStatus();
    if (token !== current) return;
    serverUpdate.value = status;
    if (!status.below_minimum) {
      await openServer();
      return;
    }
  } catch (error) {
    if (token !== current) return;
    failure.value = describeError(error);
  } finally {
    if (token === current) updating.value = false;
  }
}

async function resume(): Promise<void> {
  const token = begin('connecting');
  holdConnectingCard();
  retry.value = () => void resume();
  nativeStartPhase.value = null;
  let unlisten: UnlistenFn | undefined;
  try {
    unlisten = await onInstallPhase((phase) => {
      if (token === current) nativeStartPhase.value = phase;
    });
    const result = await autoConnect();
    if (token !== current || !result.needs_credentials) return;
    username.value = result.username ?? '';
    notice.value =
      result.username == null
        ? 'No saved login was found for this Chalie. Sign in once and it will be remembered.'
        : 'The saved Chalie login was refused. Sign in again.';
    step.value = 'credentials';
  } catch (error) {
    if (token !== current) return;
    connectingCardShown.value = true;
    nativeStartPhase.value = null;
    failure.value = describeError(error, 'start');
  } finally {
    void unlisten?.();
    if (token === current) stopConnectingCardTimer();
  }
}

async function search(): Promise<void> {
  const token = begin('searching');
  try {
    const found = await discoverServers();
    if (token !== current) return;
    servers.value = found;
    step.value = found.length > 0 ? 'found' : 'none';
  } catch (error) {
    if (token !== current) return;
    failure.value = describeError(error);
    step.value = 'none';
  }
}

async function connectTo(server: DiscoveredServer): Promise<void> {
  await useServer(server.address, server.has_master_account);
}

function chooseInstall(): void {
  address.value = localAddress.value;
  begin('install');
}

function askForAddress(): void {
  begin('server');
}

function signInToLocal(nextAddress: string, why: string): void {
  address.value = nextAddress;
  username.value = '';
  notice.value = why;
  begin('credentials');
}

function signInInstead(nextAddress: string): void {
  signInToLocal(nextAddress, ALREADY_INSTALLED);
}

async function useServer(nextAddress: string, hasAccount: boolean): Promise<void> {
  const token = begin('connecting');
  retry.value = () => void useServer(nextAddress, true);
  address.value = nextAddress;
  username.value = '';
  notice.value = hasAccount ? '' : NO_ACCOUNT_YET;
  if (!hasAccount) {
    begin('account');
    return;
  }
  try {
    const letIn = await enterWithoutCredentials(nextAddress);
    if (token !== current || letIn) return;
    begin('credentials');
  } catch (error) {
    if (token !== current) return;
    failure.value = describeError(error);
  }
}

function backToStart(): void {
  nativeStartPhase.value = null;
  username.value = '';
  notice.value = '';
  if (servers.value.length > 0) {
    begin('found');
    return;
  }
  void search();
}

function backToSaved(): void {
  address.value = savedServer.value;
  void resume();
}
</script>

<template>
  <main
    v-if="step !== 'connecting' || connectingCardShown"
    class="login-card wizard"
    :class="{ notice: step === 'server-update' }"
  >
    <button
      v-if="canReturnToSaved"
      type="button"
      class="back"
      :aria-label="`Back to ${savedServer}`"
      @click="backToSaved"
    >
      <svg
        class="back__icon"
        viewBox="0 0 24 24"
        width="14"
        height="14"
        fill="none"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
        aria-hidden="true"
      >
        <path d="m12 19-7-7 7-7" />
        <path d="M19 12H5" />
      </svg>
      Back
    </button>

    <ChalieMark :size="40" class="mark" />

    <template v-if="step === 'loading'">
      <h1>Chalie</h1>
      <p>Reading your setup…</p>
    </template>

    <template v-else-if="step === 'connecting'">
      <h1>Chalie</h1>
      <p>{{ connectingLead }}</p>
      <Message v-if="failure" tone="error" :text="failure.text" :detail="failure.detail" />
      <div class="actions">
        <button v-if="failure" type="button" class="btn btn-primary" @click="retry()">
          Try again
        </button>
        <button type="button" class="btn" @click="backToStart">
          {{ failure ? 'Use a different Chalie' : 'Cancel' }}
        </button>
      </div>
    </template>

    <template v-else-if="step === 'searching'">
      <h1>Welcome to Chalie</h1>
      <p class="searching">
        <span class="spinner" aria-hidden="true" />
        Looking for Chalie on your network…
      </p>
    </template>

    <FoundServers
      v-else-if="step === 'found'"
      :servers="servers"
      @connect="connectTo"
      @manual="askForAddress"
      @search="search"
    />

    <NoServers
      v-else-if="step === 'none'"
      :can-install="canInstall"
      @install="chooseInstall"
      @manual="askForAddress"
      @search="search"
    />

    <ServerForm v-else-if="step === 'server'" @ready="useServer" @back="backToStart" />

    <CredentialsForm
      v-else-if="step === 'credentials'"
      :key="`${address}:${username}`"
      :address="address"
      :username="username"
      :notice="notice"
      @back="backToStart"
    />

    <CreateAccount
      v-else-if="step === 'account'"
      :key="address"
      :address="address"
      :notice="notice"
      @back="backToStart"
    />

    <InstallLocal
      v-else-if="step === 'install' && canInstall"
      :address="address"
      @sign-in="signInInstead"
      @back="backToStart"
    />

    <template v-else-if="step === 'server-update'">
      <template v-if="serverUpdate">
        <h1>Update your server</h1>
        <p>
          This app needs Chalie {{ serverUpdate.minimum }} or newer. The Chalie server at
          {{ serverUpdate.address }} is version {{ serverUpdate.server }}.
        </p>
        <template v-if="serverUpdate.can_update">
          <template v-if="cannotSelfUpdate">
            <p>{{ CANNOT_SELF_UPDATE }}</p>
            <code class="command">chalie update</code>
          </template>
          <div class="actions">
            <button type="button" class="btn btn-primary" :disabled="updating" @click="update">
              {{
                updating
                  ? 'Updating… the server restarts, this can take a few minutes'
                  : 'Update server'
              }}
            </button>
          </div>
        </template>
        <p v-else>
          No Chalie release is that new yet. On the computer running Chalie, update it to
          {{ serverUpdate.minimum }} or newer.
        </p>
      </template>
      <Message
        v-if="failure"
        tone="error"
        :text="failure.text"
        :detail="failure.detail"
      />
      <div v-if="failure" class="actions">
        <button type="button" class="btn btn-primary" @click="retry()">Try again</button>
      </div>
    </template>

    <Message
      v-if="failure && step === 'none'"
      tone="error"
      :text="failure.text"
      :detail="failure.detail"
    />
  </main>
</template>
