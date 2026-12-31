export type EntityKind = 'route' | 'place' | 'post';
export type ReportTargetKind = EntityKind | 'general';

export type ReportCategory =
  | 'road_closure'
  | 'map_gpx'
  | 'outdated_info'
  | 'place_closed'
  | 'wrong_location'
  | 'site_bug'
  | 'suggestion'
  | 'other';

export interface BootstrapAuthConfig {
  enabled: boolean;
  project_id: string;
  api_key: string;
  auth_domain: string;
  providers: string[];
}

export interface BootstrapResponse {
  schema_version: number;
  catalog_version: string;
  site_url: string;
  endpoints: {
    catalog_index: string;
    posts_index: string;
    conditions: string;
    health: string;
    engagement?: string;
    reports?: string;
  };
  features: {
    blog: boolean;
    conditions_api: boolean;
    offline_packs: boolean;
    engagement?: boolean;
    reports?: boolean;
  };
  auth?: BootstrapAuthConfig | null;
}

export interface RouteCounts {
  likes: number;
  rode: number;
}

export interface PlaceCounts {
  likes: number;
  been_here: number;
}

export interface PostCounts {
  likes: number;
}

export interface EngagementSummary {
  schema_version: number;
  updated_at: string;
  routes: Record<string, RouteCounts>;
  places: Record<string, PlaceCounts>;
  posts: Record<string, PostCounts>;
}

export interface UserProfile {
  display_name: string;
  bike?: string | null;
}

export interface MeEngagement {
  uid: string;
  profile: UserProfile;
  routes: Record<string, { liked: boolean; rode: boolean; bookmarked?: boolean }>;
  places: Record<string, { liked: boolean; been_here: boolean; bookmarked?: boolean }>;
  posts: Record<string, { liked: boolean; bookmarked?: boolean }>;
}

export interface UpdateEngagementResponse {
  kind: EntityKind;
  id: string;
  liked: boolean;
  rode?: boolean;
  been_here?: boolean;
  bookmarked?: boolean;
  likes: number;
  rode_count?: number;
  been_here_count?: number;
}

export interface CreateReportRequest {
  kind: ReportTargetKind;
  id?: string;
  category: ReportCategory;
  message: string;
  page_path?: string;
}

export interface CreateReportResponse {
  status: string;
  issue_number: number;
  issue_url?: string;
}

export interface LocalCheckins {
  routes: string[];
  places: string[];
}

export interface ReportContext {
  kind: ReportTargetKind;
  id?: string;
  title?: string;
  pagePath: string;
}

export type ActiveDialog = null | 'signin' | 'profile' | 'report';

export interface AuthMockUser {
  uid: string;
  displayName?: string | null;
  idToken: string;
}

export interface RideAtlasAuthMock {
  getCurrentUser(): AuthMockUser | null;
  signIn(provider: 'apple' | 'google'): Promise<AuthMockUser>;
  signOut(): Promise<void>;
  deleteUser(): Promise<void>;
  onAuthStateChanged(cb: (user: AuthMockUser | null) => void): () => void;
}

declare global {
  interface Window {
    __RIDE_ATLAS_AUTH_MOCK__?: RideAtlasAuthMock;
  }
}
