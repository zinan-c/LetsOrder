import Taro from '@tarojs/taro'
import type { Participant, User } from '../../../shared/contracts'

const TOKEN_KEY = 'letsorder:auth:token'
const USER_KEY = 'letsorder:auth:user'

export const getToken = () => Taro.getStorageSync<string>(TOKEN_KEY) || ''
export const getUser = () => Taro.getStorageSync<User | null>(USER_KEY) || null
export function saveSession(token: string, user: User) {
  Taro.setStorageSync(TOKEN_KEY, token)
  Taro.setStorageSync(USER_KEY, user)
}
export function updateStoredUser(user: User) {
  Taro.setStorageSync(USER_KEY, user)
}
export function clearSession() {
  Taro.removeStorageSync(TOKEN_KEY)
  Taro.removeStorageSync(USER_KEY)
}
export function saveParticipant(inviteCode: string, participant: Participant | null) {
  const user = getUser()
  if (!user) return
  const key = `letsorder:participant:${user.id}:${inviteCode}`
  if (participant) Taro.setStorageSync(key, participant)
  else Taro.removeStorageSync(key)
}
export function getParticipant(inviteCode: string): Participant | null {
  const user = getUser()
  return user ? Taro.getStorageSync<Participant | null>(`letsorder:participant:${user.id}:${inviteCode}`) || null : null
}
export function saveHostClaim(inviteCode: string, token: string) {
  Taro.setStorageSync(`letsorder:host-claim:${inviteCode}`, token)
}
export function getHostClaim(inviteCode: string): string {
  return Taro.getStorageSync<string>(`letsorder:host-claim:${inviteCode}`) || ''
}
