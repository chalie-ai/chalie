import type { ThemePreference } from '../stores/theme';

export interface AuthAccount {
  id: number;
  username: string;
  name: string | null;
  avatar: string;
  is_master: boolean;
  theme: ThemePreference;
}
