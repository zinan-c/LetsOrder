import type { ActivityLog, DishRecommendation, Gathering, GatheringListItem, MenuItem, MenuItemRatingSummary, Participant, Photo } from '../../../shared/contracts'
import { apiRequest } from './client'

export const listGatherings = () => apiRequest<{ gatherings: GatheringListItem[] }>('/api/gatherings')
export const listActiveGatherings = () => apiRequest<{ gatherings: GatheringListItem[] }>('/api/gatherings/active')
export const getGathering = (inviteCode: string) =>
  apiRequest<{ gathering: Gathering }>(`/api/gatherings/${encodeURIComponent(inviteCode)}`)
export const joinByInviteCode = (inviteCode: string) =>
  apiRequest<{ gathering: Gathering; participant: Participant }>(`/api/gatherings/invite/${encodeURIComponent(inviteCode)}/participants`, 'POST', {})
export const listMenuItems = (gatheringId: string) =>
  apiRequest<{ menu_items: MenuItem[] }>(`/api/gatherings/${encodeURIComponent(gatheringId)}/menu-items`)
export const listDishRecommendations = (chefName: string, limit = 8) =>
  apiRequest<{ recommendations: DishRecommendation[] }>(`/api/chefs/${encodeURIComponent(chefName)}/dish-recommendations?limit=${limit}`)
export const listParticipants = (gatheringId: string) =>
  apiRequest<{ participants: Participant[] }>(`/api/gatherings/${encodeURIComponent(gatheringId)}/participants`)
export const listActivityLogs = (gatheringId: string) =>
  apiRequest<{ activity_logs: ActivityLog[] }>(`/api/gatherings/${encodeURIComponent(gatheringId)}/activity-logs`)
export const createGathering = (data: { title: string; description?: string; host_name: string; starts_at?: string; expires_at: string }) =>
  apiRequest<{ gathering: Gathering; host: Participant; access_token: string }>('/api/gatherings', 'POST', data)
export const updateGatheringDeadline = (id: string, expiresAt: string) =>
  apiRequest<{ gathering: Gathering }>(`/api/gatherings/${encodeURIComponent(id)}`, 'PATCH', { expires_at: expiresAt })
export const lockGathering = (id: string) =>
  apiRequest<{ gathering: Gathering }>(`/api/gatherings/${encodeURIComponent(id)}/lock`, 'POST')
export const archiveGathering = (id: string) =>
  apiRequest<{ gathering: Gathering }>(`/api/gatherings/${encodeURIComponent(id)}`, 'DELETE')
export const claimHost = (id: string, claimToken: string) =>
  apiRequest<{ participant: Participant }>(`/api/gatherings/${encodeURIComponent(id)}/host/claim`, 'POST', { claim_token: claimToken })
export type MenuDraft = { name: string; category?: string; quantity: number; unit?: string; owner_name?: string; reference_url?: string; note?: string; status?: MenuItem['status'] }
export const createMenuItem = (gatheringId: string, participantId: string, draft: MenuDraft) =>
  apiRequest<{ menu_item: MenuItem }>(`/api/gatherings/${encodeURIComponent(gatheringId)}/menu-items`, 'POST', { ...draft, created_by: participantId })
export const updateMenuItem = (item: MenuItem, participantId: string, draft: MenuDraft) =>
  apiRequest<{ menu_item: MenuItem }>(`/api/menu-items/${encodeURIComponent(item.id)}`, 'PATCH', { ...draft, updated_by: participantId, expected_revision: item.revision })
export const listRatings = (gatheringId: string) =>
  apiRequest<{ ratings: MenuItemRatingSummary[] }>(`/api/gatherings/${encodeURIComponent(gatheringId)}/menu-ratings`)
export const rateMenuItem = (itemId: string, rating: number) =>
  apiRequest<{ rating: MenuItemRatingSummary }>(`/api/menu-items/${encodeURIComponent(itemId)}/rating`, 'POST', { rating })
export const listPhotos = (gatheringId: string) =>
  apiRequest<{ photos: Photo[] }>(`/api/gatherings/${encodeURIComponent(gatheringId)}/photos`)
