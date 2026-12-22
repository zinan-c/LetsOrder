// Transport-neutral contracts shared by Web and mini program clients.
export interface User { id: string; username: string; display_name: string; role: 'admin' | 'user'; created_at: string; updated_at: string }
export interface AuthResponse { user: User; token: string; generated_password?: string | null; participant?: Participant | null }
export type GatheringStatus = 'draft' | 'active' | 'locked' | 'archived'
export interface Gathering { id: string; title: string; description?: string | null; invite_code: string; status: GatheringStatus; is_locked: boolean; starts_at?: string | null; expires_at: string; created_at: string; updated_at: string }
export interface GatheringListItem extends Gathering { item_count: number; prepared_count: number; participant_count: number }
export interface Participant { id: string; gathering_id: string; user_id?: string | null; display_name: string; role: 'host' | 'participant'; joined_at: string }
export type MenuItemStatus = 'planned' | 'prepared' | 'done' | 'cancelled'
export interface MenuItem { id: string; gathering_id: string; created_by: string; updated_by?: string | null; name: string; category?: string | null; quantity: number; unit?: string | null; owner_name?: string | null; reference_url?: string | null; note?: string | null; status: MenuItemStatus; revision: number; created_at: string; updated_at: string }
export interface MenuItemRatingSummary { menu_item_id: string; average_rating?: number | null; rating_count: number; my_rating?: number | null }
export interface DishRecommendation { dish_key: string; name: string; category?: string | null; quantity: number; unit?: string | null; reference_url?: string | null; note?: string | null; average_rating?: number | null; rating_count: number; last_made_at: string }
export interface Photo { id: string; gathering_id: string; uploaded_by: string; file_url: string; thumbnail_url?: string | null; caption?: string | null; taken_at?: string | null; created_at: string; updated_at: string }
export interface ActivityLog { id: string; gathering_id: string; actor_id?: string | null; actor_name?: string | null; action: string; target_type: string; target_id?: string | null; detail?: string | null; created_at: string }
