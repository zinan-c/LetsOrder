import Taro from '@tarojs/taro'
import type { User } from '../../../shared/contracts'

const TOKEN_KEY = 'letsorder:auth:token'
const USER_KEY = 'letsorder:auth:user'

export const getToken = () => Taro.getStorageSync<string>(TOKEN_KEY) || ''
export const getUser = () => Taro.getStorageSync<User | null>(USER_KEY) || null
export function saveSession(token: string, user: User) {
  Taro.setStorageSync(TOKEN_KEY, token)
  Taro.setStorageSync(USER_KEY, user)
}
export function clearSession() {
  Taro.removeStorageSync(TOKEN_KEY)
  Taro.removeStorageSync(USER_KEY)
}
