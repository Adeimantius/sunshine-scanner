import type {
  AlertFrequency,
  AlertInbox,
  AlertMode,
  AlertSettings,
  Dashboard,
  DataStatus,
  NewListingBody,
  NewPropertyBody,
  NoteBody,
  ObservationBody,
  Profile,
  PropertyBody,
  PropertyDetail,
  PropertyList,
  ScanRun,
  ServerSettings,
  ServerView,
  Session,
  Source,
  SourceChange,
} from "./types";

export class ApiError extends Error {
  readonly status: number;
  constructor(status: number, message: string) {
    super(message);
    this.name = "ApiError";
    this.status = status;
  }
}

export const UNREACHABLE =
  "Cannot reach Sunshine Scanner. Check that it is still running on the computer that hosts it.";

/** The profile chosen on this device. It is sent with requests so actions are recorded under it. */
let activeProfile: string | null = null;

export function setActiveProfile(id: string | null): void {
  activeProfile = id;
}

// Plain fetch() calls are used on purpose. A same-origin fetch sends an `Origin` header on
// PUT/POST, which the app's server requires; a native form post would not reliably do so.
async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  const headers: Record<string, string> = { Accept: "application/json" };
  if (activeProfile) headers["X-Profile"] = activeProfile;
  if (body !== undefined) headers["Content-Type"] = "application/json";

  let response: Response;
  try {
    response = await fetch(path, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new ApiError(0, UNREACHABLE);
  }

  const text = await response.text();
  let data: unknown = null;
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      data = null;
    }
  }
  if (!response.ok) {
    throw new ApiError(response.status, errorMessage(data, response.status));
  }
  return data as T;
}

export function errorMessage(data: unknown, status: number): string {
  if (data && typeof data === "object" && "error" in data) {
    const message = (data as { error: unknown }).error;
    if (typeof message === "string" && message.length > 0) return message;
  }
  return `The request failed (error ${status}). Try again.`;
}

export const api = {
  session: () => request<Session>("GET", "/api/session"),
  /** `year` is null for the default period, which is the newest year. */
  dashboard: (community: string, year: number | null) =>
    request<Dashboard>(
      "GET",
      `/api/dashboard?community=${encodeURIComponent(community)}${year === null ? "" : `&year=${year}`}`,
    ),
  /** Each profile's saved choices, such as which measures its overview hides. Kept on the server. */
  preferences: (profileId: string) =>
    request<Record<string, unknown>>("GET", `/api/profiles/${encodeURIComponent(profileId)}/preferences`),
  savePreferences: (profileId: string, prefs: Record<string, unknown>) =>
    request<Record<string, unknown>>("PUT", `/api/profiles/${encodeURIComponent(profileId)}/preferences`, prefs),
  /** Checks the data sources now. The same work as the weekly scan. */
  checkNow: () => request<{ run: ScanRun }>("POST", "/api/sync", {}),
  data: () => request<DataStatus>("GET", "/api/data"),
  renameProfile: (id: string, name: string) =>
    request<{ profile: Profile; profiles: Profile[] }>(
      "PUT",
      `/api/profiles/${encodeURIComponent(id)}`,
      { name },
    ),
  sources: () => request<{ sources: { source: Source; changes: SourceChange[] }[] }>("GET", "/api/sources"),
  /** Local computer only. Needs a reason, and a licence confirmation when it loosens a rule. */
  updateSource: (id: string, body: Record<string, unknown>) =>
    request<{ source: Source; recorded: SourceChange[]; changes: SourceChange[] }>(
      "PUT",
      `/api/sources/${encodeURIComponent(id)}`,
      body,
    ),
  /** Property records kept by hand. Archived ones are left out unless asked for. */
  properties: (archived: boolean) =>
    request<PropertyList>("GET", `/api/properties${archived ? "?archived=true" : ""}`),
  property: (id: number) => request<PropertyDetail>("GET", `/api/properties/${id}`),
  createProperty: (body: NewPropertyBody) => request<PropertyDetail>("POST", "/api/properties", body),
  updateProperty: (id: number, body: PropertyBody) =>
    request<PropertyDetail>("PUT", `/api/properties/${id}`, body),
  archiveProperty: (id: number, reason: string) =>
    request<PropertyDetail>("POST", `/api/properties/${id}/archive`, { reason }),
  restoreProperty: (id: number) => request<PropertyDetail>("POST", `/api/properties/${id}/restore`, {}),
  addPropertyNote: (id: number, note: NoteBody) =>
    request<PropertyDetail>("POST", `/api/properties/${id}/notes`, note),
  /** A listing is mapped to a property, with the first thing seen about it. */
  addListing: (propertyId: number, body: NewListingBody) =>
    request<PropertyDetail>("POST", `/api/properties/${propertyId}/listings`, body),
  /** What was seen on a listing on a day. Returns the property the listing is mapped to. */
  observeListing: (listingId: number, body: ObservationBody) =>
    request<PropertyDetail>("POST", `/api/listings/${listingId}/observations`, body),
  /** Corrects which property a listing belongs to. Returns the property it now belongs to. */
  moveListing: (listingId: number, propertyId: number, reason: string) =>
    request<PropertyDetail>("POST", `/api/listings/${listingId}/move`, { property_id: propertyId, reason }),
  /** Records that the selected profile has opened a property, and reads its alerts about it. */
  markViewed: (propertyId: number) =>
    request<{ viewed_at: string }>("POST", `/api/properties/${propertyId}/viewed`, {}),
  /** The selected profile's alert queue. Dismissed alerts are kept and listed only when asked for. */
  alerts: (dismissed: boolean) => request<AlertInbox>("GET", `/api/alerts${dismissed ? "?dismissed=true" : ""}`),
  alertCount: () => request<{ unread: number }>("GET", "/api/alerts/unread"),
  /** Reads or dismisses every alert named, as when a daily summary is read. All or none. */
  readAlerts: (ids: number[]) => request<AlertInbox>("POST", "/api/alerts/read", { ids }),
  dismissAlerts: (ids: number[]) => request<AlertInbox>("POST", "/api/alerts/dismiss", { ids }),
  readAllAlerts: () => request<AlertInbox>("POST", "/api/alerts/read-all", {}),
  alertSettings: () => request<AlertSettings>("GET", "/api/alerts/settings"),
  /** Sets the selected profile's defaults for the alert types named. */
  saveAlertDefaults: (rules: Record<string, boolean>) =>
    request<AlertSettings>("PUT", "/api/alerts/settings/defaults", { rules }),
  /** Each change as it happens, or one summary per property per day. */
  saveAlertFrequency: (frequency: AlertFrequency) =>
    request<AlertSettings>("PUT", "/api/alerts/settings/frequency", { frequency }),
  /** Which regions a new property has to be in to alert. Regions not named keep their setting. */
  saveAlertRegions: (rules: Record<string, boolean>) =>
    request<AlertSettings>("PUT", "/api/alerts/settings/regions", { rules }),
  /** How the selected profile treats one property: its defaults, its own choices, or off. */
  saveAlertProperty: (propertyId: number, mode: AlertMode, rules?: Record<string, boolean>) =>
    request<AlertSettings>("PUT", `/api/alerts/settings/properties/${propertyId}`, rules ? { mode, rules } : { mode }),
  server: () => request<ServerView>("GET", "/api/server"),
  saveServer: (settings: ServerSettings) => request<ServerView>("PUT", "/api/server", settings),
};
