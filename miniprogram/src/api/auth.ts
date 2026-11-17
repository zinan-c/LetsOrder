import type { AuthResponse, User } from '../../../shared/contracts'
import { apiRequest } from './client'

export const login = (username: string, password: string) =>
  apiRequest<AuthResponse>('/api/auth/login', 'POST', { username, password })
export const register = (displayName: string, inviteCode?: string) =>
  apiRequest<AuthResponse>('/api/auth/register', 'POST', { display_name: displayName, invite_code: inviteCode })
export const getMe = () => apiRequest<{ user: User }>('/api/auth/me')
export const logout = () => apiRequest<void>('/api/auth/logout', 'POST')
