import { api } from '@chalie/shared';

export interface ProfileDetails {
  id: number;
  username: string;
  name: string | null;
  gender: string | null;
  dob: string | null;
  avatar: string;
  is_master: boolean;
  introduction: string | null;
}

export interface ProfileDetailsInput {
  name: string | null;
  gender: string | null;
  dob: string | null;
  avatar: string | null;
}

interface SingleEnvelope<T> {
  success: true;
  result: T;
}

export const profile = {
  async details(): Promise<ProfileDetails> {
    const body = await api.get<SingleEnvelope<ProfileDetails>>('/api/profile/details/-1');
    return body.result;
  },

  async update(input: ProfileDetailsInput): Promise<ProfileDetails> {
    const body = await api.post<SingleEnvelope<ProfileDetails>>('/api/profile/details/-1', input);
    return body.result;
  },

  async rename(username: string): Promise<ProfileDetails> {
    const body = await api.post<SingleEnvelope<ProfileDetails>>('/api/profile/username/-1', {
      username,
    });
    return body.result;
  },

  async changePassword(currentPassword: string, newPassword: string): Promise<void> {
    await api.post('/api/profile/password/-1', {
      current_password: currentPassword,
      new_password: newPassword,
    });
  },

  async uploadAvatar(blob: Blob): Promise<{ avatar: string }> {
    const formData = new FormData();
    formData.append('file', blob, 'avatar.png');
    const body = await api.upload<SingleEnvelope<{ avatar: string }>>(
      '/api/profile/avatar/-1',
      formData,
    );
    return body.result;
  },
};