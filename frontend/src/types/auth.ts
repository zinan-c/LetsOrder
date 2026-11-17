import type { Participant } from './gathering';
import type { User } from '../../../shared/contracts';
export type { User } from '../../../shared/contracts';

export interface AuthResponse {
  user: User;
  token: string;
  generated_password?: string | null;
  participant?: Participant | null;
}
