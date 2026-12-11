import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { UnlistenFn } from '@tauri-apps/api/event';

export type { UnlistenFn };

export interface SetupState {
  server: string | null;
  local: string | null;
  can_install: boolean;
}

export interface DiscoveredServer {
  name: string;
  address: string;
  has_master_account: boolean;
  installed_local: boolean;
}

export interface ServerStatus {
  has_master_account: boolean;
}

export interface ResolvedServer {
  address: string;
  status: ServerStatus;
}

export type InstallPhase =
  | 'installing'
  | 'starting'
  | 'waiting'
  | 'creating_account'
  | 'connecting';

export interface AutoConnectResult {
  needs_credentials: boolean;
  username: string | null;
}

export function getSetupState(): Promise<SetupState> {
  return invoke<SetupState>('get_setup_state');
}

export function discoverServers(): Promise<DiscoveredServer[]> {
  return invoke<DiscoveredServer[]>('discover_servers');
}

export function resolveServer(input: string): Promise<ResolvedServer> {
  return invoke<ResolvedServer>('resolve_server', { input });
}

export function connect(
  address: string,
  username: string,
  password: string,
): Promise<void> {
  return invoke<void>('connect', { address, username, password });
}

export function enterWithoutCredentials(address: string): Promise<boolean> {
  return invoke<boolean>('enter_without_credentials', { address });
}

export function autoConnect(): Promise<AutoConnectResult> {
  return invoke<AutoConnectResult>('auto_connect');
}

export function installLocal(username: string, password: string): Promise<void> {
  return invoke<void>('install_local', { username, password });
}

export function createAccount(
  address: string,
  username: string,
  password: string,
): Promise<void> {
  return invoke<void>('create_account', { address, username, password });
}

export function onInstallOutput(show: (line: string) => void): Promise<UnlistenFn> {
  return listen<string>('install-output', (event) => show(event.payload));
}

export function onInstallPhase(show: (phase: InstallPhase) => void): Promise<UnlistenFn> {
  return listen<InstallPhase>('install-phase', (event) => show(event.payload));
}
