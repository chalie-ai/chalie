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
}

export interface ServerStatus {
  has_master_account: boolean;
}

export interface ResolvedServer {
  address: string;
  status: ServerStatus;
}

export type InstallPhase = 'installing' | 'starting' | 'waiting' | 'connecting';

export interface AutoConnectResult {
  needs_sign_in: boolean;
}

export interface ServerUpdateStatus {
  server: string;
  minimum: string;
  below_minimum: boolean;
  can_update: boolean;
  address: string;
}

export interface UpdateStarted {
  started: boolean;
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

export function signIn(address: string): Promise<void> {
  return invoke<void>('sign_in', { address });
}

export function autoConnect(): Promise<AutoConnectResult> {
  return invoke<AutoConnectResult>('auto_connect');
}

export function installLocal(): Promise<void> {
  return invoke<void>('install_local');
}

export function serverUpdateStatus(): Promise<ServerUpdateStatus> {
  return invoke<ServerUpdateStatus>('server_update_status');
}

export function updateServer(): Promise<UpdateStarted> {
  return invoke<UpdateStarted>('update_server');
}

export function openServer(): Promise<void> {
  return invoke<void>('open_server');
}

export function onInstallOutput(show: (line: string) => void): Promise<UnlistenFn> {
  return listen<string>('install-output', (event) => show(event.payload));
}

export function onInstallPhase(show: (phase: InstallPhase) => void): Promise<UnlistenFn> {
  return listen<InstallPhase>('install-phase', (event) => show(event.payload));
}
