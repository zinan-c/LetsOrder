import type { Gathering, GatheringListItem, MenuItem, Participant } from '../../../shared/contracts'
import { apiRequest } from './client'

export const listGatherings = () => apiRequest<{ gatherings: GatheringListItem[] }>('/api/gatherings')
export const listActiveGatherings = () => apiRequest<{ gatherings: GatheringListItem[] }>('/api/gatherings/active')
export const getGathering = (inviteCode: string) =>
  apiRequest<{ gathering: Gathering }>(`/api/gatherings/${encodeURIComponent(inviteCode)}`)
export const joinByInviteCode = (inviteCode: string) =>
  apiRequest<{ gathering: Gathering; participant: Participant }>(`/api/gatherings/invite/${encodeURIComponent(inviteCode)}/participants`, 'POST', {})
export const listMenuItems = (gatheringId: string) =>
  apiRequest<{ menu_items: MenuItem[] }>(`/api/gatherings/${encodeURIComponent(gatheringId)}/menu-items`)
