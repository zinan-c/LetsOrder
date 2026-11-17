// Transport-neutral contracts shared by Web and mini program clients.
export interface User { id: string; username: string; display_name: string; role: 'admin' | 'user'; created_at: string; updated_at: string }
export interface AuthResponse { user: User; token: string; generated_password?: string | null }
export type GatheringStatus = 'draft' | 'active' | 'locked' | 'archived'
export interface Gathering { id: string; title: string; description?: string | null; invite_code: string; status: GatheringStatus; is_locked: boolean; starts_at?: string | null; expires_at: string; created_at: string; updated_at: string }
export interface GatheringListItem extends Gathering { item_count: number; prepared_count: number; participant_count: number }
export interface Participant { id: string; gathering_id: string; user_id?: string | null; display_name: string; role: string; joined_at: string }
export type MenuItemStatus = 'planned' | 'prepared' | 'done' | 'cancelled'
export interface MenuItem { id: string; gathering_id: string; created_by: string; name: string; category?: string | null; quantity: number; unit?: string | null; owner_name?: string | null; note?: string | null; status: MenuItemStatus; revision: number; created_at: string; updated_at: string }
