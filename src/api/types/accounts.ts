export interface PlatformAccountView {
  id: string;
  profileId: number;
  platform: string;
  url: string;
  username: string;
  hasPassword: boolean;
  hasTotp: boolean;
  note: string;
  updated: number;
}

export interface PlatformAccountInput {
  id?: string;
  profileId: number;
  platform: string;
  url: string;
  username: string;
  password?: string;
  totpSecret?: string;
  keepPassword?: boolean;
  keepTotp?: boolean;
  note: string;
}

export interface TotpPreview {
  code: string;
  remaining: number;
  period: number;
}
