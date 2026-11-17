import Taro from '@tarojs/taro'

export const gatheringUrl = (inviteCode: string) =>
  `/pages/gathering/index?inviteCode=${encodeURIComponent(inviteCode)}`
export const joinUrl = (inviteCode?: string) =>
  `/pages/join/index${inviteCode ? `?inviteCode=${encodeURIComponent(inviteCode)}` : ''}`
export const loginUrl = (inviteCode?: string) =>
  `/pages/login/index${inviteCode ? `?inviteCode=${encodeURIComponent(inviteCode)}` : ''}`
export const goTo = (url: string) => Taro.navigateTo({ url })
