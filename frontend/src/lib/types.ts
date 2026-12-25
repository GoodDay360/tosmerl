export type MediaType = 'movie' | 'tv' | 'anime'
export type AudioVariant = 'sub' | 'dub'
export type Flavor = 'latte' | 'frappe' | 'macchiato' | 'mocha'
export type ThemeMode = Flavor | 'system'
export type Accent =
  | 'rosewater'
  | 'flamingo'
  | 'pink'
  | 'mauve'
  | 'red'
  | 'peach'
  | 'yellow'
  | 'green'
  | 'teal'
  | 'sky'
  | 'blue'
  | 'lavender'
export type LocaleCode = 'en' | 'km'

export interface User {
  id: string
  username: string
  role: 'user' | 'admin'
  locale?: LocaleCode
  theme?: ThemeMode
  disabled_at?: string | null
  password_set?: boolean
  must_change_password?: boolean
  api_access_enabled?: boolean
}

export interface SessionResponse {
  authenticated: boolean
  user?: User
  csrf_token?: string
  /** Present for cross-origin logins when cookies may be blocked. */
  session_token?: string
  must_change_password?: boolean
}

export interface CsrfResponse {
  csrf_token: string
  expires_at?: string
}

export interface LoginResponse {
  user: User
  csrf_token: string
  /** Present for cross-origin logins when cookies may be blocked. */
  session_token?: string
  must_change_password: boolean
}

export interface UserSettings {
  locale: LocaleCode
  theme: ThemeMode
  accent?: Accent
  role?: 'user' | 'admin'
  api_access_enabled?: boolean
  must_change_password?: boolean
}

export interface StaleFlag {
  stale?: boolean
}

export interface TitleCard {
  title_ref: string
  type: MediaType
  simkl_id: string | number
  title: string
  overview?: string | null
  poster_url?: string | null
  fanart_url?: string | null
  year?: number | null
  genres?: string[]
  rating?: number | null
  status?: string | null
  simkl_url?: string | null
  stale?: boolean
}

export interface TitleUserState {
  favorited?: boolean
  favorite_category_ids?: string[]
  progress?: ProgressView | null
}

export interface Season {
  season: number
  name?: string | null
  episode_count?: number | null
}

export interface TitleDetail extends TitleCard {
  ids?: Record<string, string | number | null | undefined>
  runtime?: number | null
  release_date?: string | null
  seasons?: Season[]
  user_state?: TitleUserState | null
  cast?: Array<string | { name?: string | null }> | null
  director?: string | null
  quality?: string | null
  maturity_rating?: string | null
}

export interface Episode {
  season: number
  episode: number
  title: string
  overview?: string | null
  air_date?: string | null
  runtime?: number | null
  still_url?: string | null
}

export interface Paged<T> {
  items: T[]
  page: number
  limit: number
  has_more?: boolean
}

export interface CategoryView {
  id: string
  name: string
  is_default: boolean
  sort_order: number
  favorite_count?: number
  created_at?: string
  updated_at?: string
}

export interface FavoriteView {
  title_ref: string
  type: MediaType
  ids?: Record<string, string | number | null | undefined>
  category_ids: string[]
  created_at?: string
  updated_at?: string
  title?: TitleCard | null
}

export interface ProgressView {
  id: string
  title_ref: string
  type: MediaType
  season?: number | null
  episode?: number | null
  position_seconds: number | null
  duration_seconds?: number | null
  watched: boolean
  client_updated_at?: string | null
  provider_id?: string | null
  created_at?: string
  updated_at?: string
  title?: TitleCard | null
}

export interface Capabilities {
  progress: boolean
  seek: boolean
  resume: boolean
  subtitles: boolean
}

export type PostMessageCanonicalEvent =
  | 'play'
  | 'pause'
  | 'ended'
  | 'time'
  | 'seeked'
  | 'duration'
  | 'error'
  | 'ready'
  | 'ignore'

export interface PostMessageCommandConfig {
  message: Record<string, unknown>
  value_field?: string
}

export type PostMessageValue = string | number | boolean | null

export interface PostMessageRule {
  event: string
  when?: Record<string, PostMessageValue>
  emit: PostMessageCanonicalEvent | 'source-change'
  position?: string | string[]
  duration?: string | string[]
  message?: string
  message_field?: string
  media_type?: string
  external_id?: string | string[]
  season?: string
  episode?: string
}

export interface PostMessageConfig {
  match?: Record<string, string | number | boolean>
  event_field?: string
  event_fields?: string[]
  event_prefix?: string
  data_field?: string
  payload_fallback?: boolean
  ready_on_load?: boolean
  events?: Record<string, PostMessageCanonicalEvent>
  rules?: PostMessageRule[]
  commands?: Record<string, PostMessageCommandConfig>
}

export interface ProviderInfo {
  id: string
  name: string
  priority: number
  supported_types: MediaType[]
  source_type: 'direct'
  capabilities: Capabilities
  allowed_origins: string[]
  external_audio_switch?: boolean
  adapter?: string
  postmessage?: PostMessageConfig
}

export interface AdminCatalogStatus {
  installed_version: string | null
  installed_at?: string | null
  remote_version: string | null
  update_available: boolean
  source_url: string | null
  error: string | null
  auto_sync: boolean
  auto_sync_interval_seconds?: number
}

export interface ResolveSource {
  provider_id: string
  priority: number
  url: string
  source_type: 'direct' | 'torrent'
  capabilities?: Capabilities
  allowed_origins?: string[]
  is_trailer?: boolean
  video_id?: string
  season?: number | null
  episode?: number | null
}

export interface WatchLink {
  name: string
  url: string
  source?: string
}

export interface ResolveResponse {
  title_ref: string
  type: MediaType
  season?: number | null
  episode?: number | null
  availability: 'playable' | 'where_to_watch' | 'not_available'
  selected_provider_id?: string | null
  sources: ResolveSource[]
  where_to_watch: WatchLink[]
}

export interface TokenMeta {
  id: string
  name: string
  prefix: string
  scopes: string[]
  created_at: string
  expires_at: string
  last_used_at?: string | null
  revoked_at?: string | null
  status: 'active' | 'expired' | 'revoked' | string
}

export interface AdminUser {
  id: string
  username: string
  role: 'user' | 'admin'
  disabled_at?: string | null
  password_set?: boolean
  must_change_password?: boolean
  api_access_enabled: boolean
  active_tokens?: number
  created_at?: string
  last_login_at?: string | null
}

export interface ProviderDefaults {
  movie: string
  tv: string
  anime: string
}

export interface AdminProvider extends ProviderInfo {
  enabled: boolean
  base_url?: string | null
  rights_source?: string | null
  supports_admin_mappings?: boolean
  id_types?: Record<string, string>
  default_id_types?: Record<string, string>
  id_type_overrides?: Record<string, string>
}

export interface Mapping {
  id: string
  provider_id: string
  title_ref: string
  type?: MediaType
  video_id: string
  url?: string | null
  season?: number | null
  episode?: number | null
  rights_source: string
  rights_url?: string | null
  label?: string | null
  is_trailer?: boolean
  active: boolean
  created_at?: string
  updated_at?: string
}

export interface AdminStats {
  users?: { total: number; active: number; admins: number } | number
  favorites_total?: number
  progress_total?: number
  active_tokens?: number
  api_requests_today?: number
  [key: string]: unknown
}

export interface AdminApiControl {
  user_id: string
  username: string
  api_access_enabled: boolean
  active_tokens: number
  total_requests: number
  last_used_at?: string | null
}

export interface AdminToken {
  id: string
  name: string
  prefix: string
  scopes: string[]
  created_at?: string
  expires_at?: string
  last_used_at?: string | null
  request_count?: number
  status?: string
  revoked_at?: string | null
}

export interface AuditLog {
  id: string
  created_at: string
  actor_type?: string
  actor_label?: string | null
  action: string
  target_type?: string | null
  target_id?: string | null
  target_label?: string | null
  ip?: string | null
  metadata?: Record<string, unknown> | null
}

export interface SimklStatus {
  configured: boolean
  cache?: {
    hit_rate?: number
    hits?: number
    misses?: number
    memory_entries?: number
    memory_bytes?: number
    db_rows?: number
  }
  calls_today?: number
  recent_429?: { count?: number; events?: Array<{ at?: string; endpoint?: string; retry_after_seconds?: number }> }
  paused_until?: string | null
  last_success_at?: string | null
  capabilities?: Record<string, unknown>
}
