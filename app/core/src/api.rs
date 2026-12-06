//! JSON API and static interface for both the local window and LAN browsers.

use std::net::IpAddr;
use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::alerts;
use crate::error::Error;
use crate::guard;
use crate::listings::{self, NewListing, ObservationInput};
use crate::market;
use crate::properties::{self, CollectionMethod, NewProperty, NoteInput, PropertyInput};
use crate::scheduler;
use crate::settings::{self, ServerSettingsInput};
use crate::sources;
use crate::state::{AppState, Listener, ListenerKind};
use crate::viewed;

/// Header carrying the profile chosen in the interface. It is not proof of who is acting.
pub const PROFILE_HEADER: &str = "x-profile";
const MAX_PREFERENCES_BYTES: usize = 32 * 1024;

pub fn json_error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

pub struct ApiError(Error);

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        ApiError(e)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match &self.0 {
            Error::Validation(_) | Error::ProfileRequired => StatusCode::BAD_REQUEST,
            Error::NotFound(_) => StatusCode::NOT_FOUND,
            Error::Forbidden(_) => StatusCode::FORBIDDEN,
            Error::Upstream(_) => StatusCode::BAD_GATEWAY,
            Error::Db(_) | Error::Io(_) | Error::Internal(_) => {
                tracing::error!("request failed: {}", self.0);
                return json_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Something went wrong inside the app. Details are in the app log.",
                );
            }
        };
        json_error(status, &self.0.to_string())
    }
}

type ApiResult = Result<Json<Value>, ApiError>;

/// Builds the router for one listener. `listener` decides whether local-only actions work.
pub fn router(state: Arc<AppState>, listener: Listener) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/session", get(session))
        .route("/api/profiles/{id}", put(rename_profile))
        .route(
            "/api/profiles/{id}/preferences",
            get(get_preferences).put(put_preferences),
        )
        .route("/api/server", get(get_server).put(put_server))
        .route("/api/dashboard", get(dashboard))
        .route("/api/data", get(data_status))
        .route("/api/sync", post(sync_now))
        .route("/api/sources", get(list_sources))
        .route("/api/sources/{id}", put(update_source))
        .route(
            "/api/properties",
            get(list_properties).post(create_property),
        )
        .route(
            "/api/properties/{id}",
            get(get_property).put(update_property),
        )
        .route("/api/properties/{id}/viewed", post(mark_property_viewed))
        .route("/api/properties/{id}/archive", post(archive_property))
        .route("/api/properties/{id}/restore", post(restore_property))
        .route("/api/properties/{id}/notes", post(add_property_note))
        .route("/api/properties/{id}/listings", post(add_listing))
        .route("/api/listings/{id}/observations", post(add_observation))
        .route("/api/listings/{id}/move", post(move_listing))
        .route("/api/alerts", get(get_alerts))
        .route("/api/alerts/unread", get(alerts_unread))
        .route("/api/alerts/read-all", post(read_all_alerts))
        .route("/api/alerts/read", post(read_alerts))
        .route("/api/alerts/dismiss", post(dismiss_alerts))
        .route("/api/alerts/settings", get(get_alert_settings))
        .route("/api/alerts/settings/defaults", put(put_alert_defaults))
        .route("/api/alerts/settings/frequency", put(put_alert_frequency))
        .route("/api/alerts/settings/regions", put(put_alert_regions))
        .route(
            "/api/alerts/settings/properties/{id}",
            put(put_alert_property),
        )
        .route("/api/alerts/{id}/read", post(read_alert))
        .route("/api/alerts/{id}/dismiss", post(dismiss_alert))
        .route(
            "/api/{*rest}",
            get(api_not_found)
                .put(api_not_found)
                .post(api_not_found)
                .delete(api_not_found),
        )
        .fallback(static_files)
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            guard::guard,
        ))
        .layer(Extension(listener))
        .with_state(state)
}

fn require_local(listener: Listener) -> Result<(), ApiError> {
    if listener.kind == ListenerKind::Local {
        Ok(())
    } else {
        Err(
            Error::Forbidden("This can be changed only on the computer that runs the app.".into())
                .into(),
        )
    }
}

/// The profile named in the request header, if any. An unknown id is an error, not "no profile".
fn selected_profile(state: &AppState, headers: &HeaderMap) -> Result<Option<String>, ApiError> {
    let Some(value) = headers.get(PROFILE_HEADER) else {
        return Ok(None);
    };
    let id = value
        .to_str()
        .map_err(|_| Error::validation("The selected profile is not valid."))?;
    match state.db.get_profile(id)? {
        Some(p) => Ok(Some(p.id)),
        None => Err(Error::validation(
            "The selected profile no longer exists. Choose a profile again.",
        )
        .into()),
    }
}

async fn api_not_found() -> Response {
    json_error(StatusCode::NOT_FOUND, "There is nothing at this address.")
}

async fn health() -> Json<Value> {
    Json(json!({ "ok": true }))
}

async fn session(
    State(state): State<Arc<AppState>>,
    Extension(listener): Extension<Listener>,
) -> ApiResult {
    Ok(Json(json!({
        "app": "Sunshine Scanner",
        "profiles": state.db.list_profiles()?,
        "is_local": listener.kind == ListenerKind::Local,
    })))
}

#[derive(Deserialize)]
struct RenameBody {
    name: String,
}

async fn rename_profile(
    State(state): State<Arc<AppState>>,
    Extension(listener): Extension<Listener>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<RenameBody>,
) -> ApiResult {
    require_local(listener)?;
    let actor = selected_profile(&state, &headers)?;
    let old = state.db.get_profile(&id)?.map(|p| p.name);
    let profile = state.db.rename_profile(&id, &body.name)?;
    state.db.record_audit(
        actor.as_deref(),
        "profile.rename",
        &format!("{id}: {:?} -> {:?}", old.unwrap_or_default(), profile.name),
    )?;
    Ok(Json(
        json!({ "profile": profile, "profiles": state.db.list_profiles()? }),
    ))
}

async fn get_preferences(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> ApiResult {
    Ok(Json(Value::Object(state.db.get_preferences(&id)?)))
}

async fn put_preferences(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult {
    let Value::Object(prefs) = body else {
        return Err(Error::validation("Preferences must be a JSON object.").into());
    };
    let size = serde_json::to_vec(&prefs)
        .map(|v| v.len())
        .unwrap_or(usize::MAX);
    if size > MAX_PREFERENCES_BYTES {
        return Err(Error::validation("Those preferences are too large to save.").into());
    }
    state.db.set_preferences(&id, &prefs)?;
    Ok(Json(Value::Object(prefs)))
}

fn host_for_url(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    }
}

fn server_view(state: &AppState, warnings: Vec<String>) -> Value {
    let settings = state.settings();
    let runtime = state.runtime();
    let started_with = runtime.started_with;
    let restart_required = started_with != Some(settings.socket_addr());

    let lan_ip = settings::primary_lan_ip();
    let share_ip = if settings.bind_address.is_loopback() {
        None
    } else if settings.bind_address.is_unspecified() {
        lan_ip
    } else {
        Some(settings.bind_address)
    };
    // Only offer a link the running server is actually reachable on.
    let share_url = match (runtime.lan_addr, share_ip) {
        (Some(addr), Some(ip)) => Some(format!("http://{}:{}", host_for_url(ip), addr.port())),
        _ => None,
    };

    json!({
        "settings": settings,
        "runtime": runtime,
        "restart_required": restart_required,
        "share_url": share_url,
        "this_computer_lan_address": lan_ip,
        "local_url": format!("http://{}", runtime.local_addr),
        "warnings": warnings,
    })
}

async fn get_server(
    State(state): State<Arc<AppState>>,
    Extension(listener): Extension<Listener>,
) -> ApiResult {
    require_local(listener)?;
    Ok(Json(server_view(&state, Vec::new())))
}

async fn put_server(
    State(state): State<Arc<AppState>>,
    Extension(listener): Extension<Listener>,
    headers: HeaderMap,
    Json(input): Json<ServerSettingsInput>,
) -> ApiResult {
    require_local(listener)?;
    let actor = selected_profile(&state, &headers)?;
    let runtime = state.runtime();
    let held = runtime.lan_addr.or(Some(runtime.local_addr));
    let (new_settings, warnings) = settings::validate(&input, held)?;
    settings::save(&state.db, &new_settings)?;
    let detail = format!(
        "address {} port {} extra hosts {:?} reports {}",
        new_settings.bind_address,
        new_settings.port,
        new_settings.extra_hosts,
        new_settings.reports_dir.display()
    );
    state.set_settings(new_settings);
    state
        .db
        .record_audit(actor.as_deref(), "server.settings", &detail)?;
    Ok(Json(server_view(&state, warnings)))
}

#[derive(Deserialize)]
struct DashboardQuery {
    community: Option<String>,
    year: Option<String>,
}

async fn dashboard(
    State(state): State<Arc<AppState>>,
    Query(q): Query<DashboardQuery>,
) -> ApiResult {
    let community = q.community.as_deref().unwrap_or(market::DEFAULT_COMMUNITY);
    let year = match q.year.as_deref().map(str::trim).filter(|y| !y.is_empty()) {
        None => None,
        Some(text) => Some(
            text.parse::<i32>()
                .ok()
                .filter(|y| (1900..=2200).contains(y))
                .ok_or_else(|| {
                    Error::validation("The year must be a four-digit year, for example 2025.")
                })?,
        ),
    };
    Ok(Json(market::dashboard_for(
        &state.db,
        community,
        year,
        chrono::Utc::now(),
    )?))
}

async fn data_status(State(state): State<Arc<AppState>>) -> ApiResult {
    let now = chrono::Utc::now();
    let next = scheduler::next_slot_after(now);
    let latest = state.db.recent_runs(10)?;
    let overview = market::data_overview(&state.db, now)?;
    Ok(Json(json!({
        "schedule": {
            "description": "Every Sunday at 8:00 am Vancouver time",
            "time_zone": "America/Vancouver",
            "next_run": next.to_rfc3339(),
        },
        "last_run": latest.first(),
        "recent_runs": latest,
        "sources": overview["sources"],
        "imports": overview["imports"],
    })))
}

async fn list_sources(State(state): State<Arc<AppState>>) -> ApiResult {
    let mut out = Vec::new();
    for source in sources::list(&state.db)? {
        let history = sources::changes(&state.db, &source.id, 25)?;
        out.push(json!({ "source": source, "changes": history }));
    }
    Ok(Json(json!({ "sources": out })))
}

#[derive(Deserialize)]
struct SourceUpdateBody {
    #[serde(flatten)]
    update: sources::SourceUpdate,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    reviewed_terms: bool,
}

/// Changes a source's approval, trust or usage rules. Only on the computer that runs the app:
/// these rules decide what data the app may collect and show, and with no login the network is
/// the only boundary, so a device on the network may read them but not change them.
async fn update_source(
    State(state): State<Arc<AppState>>,
    Extension(listener): Extension<Listener>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<SourceUpdateBody>,
) -> ApiResult {
    require_local(listener)?;
    let actor = selected_profile(&state, &headers)?;
    let recorded = sources::update(
        &state.db,
        &id,
        &body.update,
        actor.as_deref(),
        &body.reason,
        body.reviewed_terms,
    )?;
    if recorded.is_empty() {
        return Err(
            Error::validation("Nothing was changed. Choose a different setting first.").into(),
        );
    }
    let source = sources::get(&state.db, &id)?;
    let history = sources::changes(&state.db, &id, 25)?;
    Ok(Json(
        json!({ "source": source, "recorded": recorded, "changes": history }),
    ))
}

// ---- property records (ticket #11) ------------------------------------------------------------
//
// Either profile may add and change property records, from any device on the network, because
// the household shares them. Every write needs a selected profile, so it is attributed, and the
// usual `Origin` check applies. Nothing can be deleted: a record is archived.

fn require_profile(state: &AppState, headers: &HeaderMap) -> Result<String, ApiError> {
    selected_profile(state, headers)?.ok_or_else(|| Error::ProfileRequired.into())
}

/// Reads a request body ourselves, so a wrong type gives a readable message instead of a
/// framework error page.
fn from_body<T: DeserializeOwned>(body: Value) -> Result<T, ApiError> {
    serde_json::from_value(body)
        .map_err(|_| Error::validation("Check the numbers and try again.").into())
}

fn property_id(raw: &str) -> Result<i64, ApiError> {
    raw.parse::<i64>().ok().filter(|id| *id > 0).ok_or_else(|| {
        Error::NotFound("There is no property record with that number.".into()).into()
    })
}

#[derive(Deserialize)]
struct PropertyListQuery {
    archived: Option<bool>,
}

async fn list_properties(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<PropertyListQuery>,
) -> ApiResult {
    // What this profile has and has not seen. Without a profile there is nothing to say.
    let mut views = match selected_profile(&state, &headers)? {
        Some(profile) => Some(viewed::states(&state.db, &profile)?),
        None => None,
    };
    let communities: Vec<Value> = market::COMMUNITIES
        .iter()
        .map(|c| json!({ "id": c.id, "name": c.name }))
        .collect();
    // Each property carries what its most recently seen listing last looked like, if it has one.
    let mut current = listings::current_by_property(&state.db)?;
    let properties: Vec<Value> = properties::list(&state.db, q.archived.unwrap_or(false))?
        .into_iter()
        .map(|p| {
            let listing = current.remove(&p.id);
            let seen = views.as_mut().and_then(|m| m.remove(&p.id));
            let mut v = json!(p);
            v["current_listing"] = json!(listing);
            v["last_viewed_at"] = json!(seen.as_ref().and_then(|s| s.last_viewed_at.clone()));
            v["unseen"] = json!(seen.map(|s| s.unseen).unwrap_or(0));
            v
        })
        .collect();
    Ok(Json(json!({
        "properties": properties,
        "communities": communities,
        "archived_count": properties::archived_count(&state.db)?,
    })))
}

async fn get_property(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult {
    let id = property_id(&id)?;
    let detail = properties::detail(&state.db, id)?;
    let mut v = json!(detail);
    // When this profile last opened it, from before this visit. Opening it is recorded by a
    // separate request, so a page that reads this can still say what changed since.
    if let Some(profile) = selected_profile(&state, &headers)? {
        v["last_viewed_at"] = json!(viewed::last_viewed_at(&state.db, &profile, id)?);
    }
    Ok(Json(v))
}

/// Records that the selected profile has now opened a property, and reads its alerts about it.
async fn mark_property_viewed(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult {
    let profile = require_profile(&state, &headers)?;
    let at = viewed::mark(&state.db, &profile, property_id(&id)?)?;
    Ok(Json(json!({ "viewed_at": at })))
}

#[derive(Deserialize)]
struct InboxQuery {
    dismissed: Option<bool>,
}

async fn get_alerts(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<InboxQuery>,
) -> ApiResult {
    let profile = require_profile(&state, &headers)?;
    Ok(Json(json!(alerts::inbox(
        &state.db,
        &profile,
        q.dismissed.unwrap_or(false)
    )?)))
}

async fn alerts_unread(State(state): State<Arc<AppState>>, headers: HeaderMap) -> ApiResult {
    let profile = require_profile(&state, &headers)?;
    Ok(Json(
        json!({ "unread": alerts::unread_count(&state.db, &profile)? }),
    ))
}

async fn read_all_alerts(State(state): State<Arc<AppState>>, headers: HeaderMap) -> ApiResult {
    let profile = require_profile(&state, &headers)?;
    alerts::mark_all_read(&state.db, &profile)?;
    Ok(Json(json!(alerts::inbox(&state.db, &profile, false)?)))
}

fn alert_id(raw: &str) -> Result<i64, ApiError> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| Error::NotFound("There is no alert with that number.".into()).into())
}

async fn read_alert(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult {
    let profile = require_profile(&state, &headers)?;
    alerts::mark_read(&state.db, &profile, alert_id(&id)?)?;
    Ok(Json(json!(alerts::inbox(&state.db, &profile, false)?)))
}

async fn dismiss_alert(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult {
    let profile = require_profile(&state, &headers)?;
    alerts::dismiss(&state.db, &profile, alert_id(&id)?)?;
    Ok(Json(json!(alerts::inbox(&state.db, &profile, false)?)))
}

#[derive(Deserialize)]
struct IdsBody {
    #[serde(default)]
    ids: Vec<i64>,
}

/// Reads several alerts at once, as when a daily summary is read.
async fn read_alerts(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult {
    let profile = require_profile(&state, &headers)?;
    let body: IdsBody = from_body(body)?;
    alerts::mark_read_many(&state.db, &profile, &body.ids)?;
    Ok(Json(json!(alerts::inbox(&state.db, &profile, false)?)))
}

/// Dismisses several alerts at once, as when a daily summary is dismissed.
async fn dismiss_alerts(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult {
    let profile = require_profile(&state, &headers)?;
    let body: IdsBody = from_body(body)?;
    alerts::dismiss_many(&state.db, &profile, &body.ids)?;
    Ok(Json(json!(alerts::inbox(&state.db, &profile, false)?)))
}

async fn put_alert_frequency(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult {
    let profile = require_profile(&state, &headers)?;
    let input: alerts::FrequencyInput = from_body(body)?;
    alerts::set_frequency(&state.db, &profile, &input)?;
    Ok(Json(json!(alerts::settings(&state.db, &profile)?)))
}

async fn put_alert_regions(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult {
    let profile = require_profile(&state, &headers)?;
    let input: alerts::RegionsInput = from_body(body)?;
    alerts::set_regions(&state.db, &profile, &input)?;
    Ok(Json(json!(alerts::settings(&state.db, &profile)?)))
}

async fn get_alert_settings(State(state): State<Arc<AppState>>, headers: HeaderMap) -> ApiResult {
    let profile = require_profile(&state, &headers)?;
    Ok(Json(json!(alerts::settings(&state.db, &profile)?)))
}

async fn put_alert_defaults(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult {
    let profile = require_profile(&state, &headers)?;
    let input: alerts::DefaultsInput = from_body(body)?;
    alerts::set_defaults(&state.db, &profile, &input)?;
    Ok(Json(json!(alerts::settings(&state.db, &profile)?)))
}

async fn put_alert_property(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult {
    let profile = require_profile(&state, &headers)?;
    let input: alerts::PropertyRulesInput = from_body(body)?;
    alerts::set_property(&state.db, &profile, property_id(&id)?, &input)?;
    Ok(Json(json!(alerts::settings(&state.db, &profile)?)))
}

async fn create_property(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult {
    let actor = require_profile(&state, &headers)?;
    let new: NewProperty = from_body(body)?;
    let made = properties::create(&state.db, &new, Some(&actor), CollectionMethod::Manual)?;
    Ok(Json(json!(made)))
}

async fn update_property(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult {
    let actor = require_profile(&state, &headers)?;
    let input: PropertyInput = from_body(body)?;
    let edited = properties::update(&state.db, property_id(&id)?, &input, Some(&actor))?;
    Ok(Json(json!(edited)))
}

#[derive(Deserialize, Default)]
struct ReasonBody {
    #[serde(default)]
    reason: String,
}

async fn archive_property(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult {
    let actor = require_profile(&state, &headers)?;
    let body: ReasonBody = from_body(body)?;
    let archived = properties::archive(&state.db, property_id(&id)?, Some(&actor), &body.reason)?;
    Ok(Json(json!(archived)))
}

async fn restore_property(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult {
    let actor = require_profile(&state, &headers)?;
    let restored = properties::restore(&state.db, property_id(&id)?, Some(&actor))?;
    Ok(Json(json!(restored)))
}

async fn add_property_note(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult {
    let actor = require_profile(&state, &headers)?;
    let note: NoteInput = from_body(body)?;
    let updated = properties::add_note(
        &state.db,
        property_id(&id)?,
        &note,
        Some(&actor),
        CollectionMethod::Manual,
    )?;
    Ok(Json(json!(updated)))
}

async fn add_listing(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult {
    let actor = require_profile(&state, &headers)?;
    let new: NewListing = from_body(body)?;
    let updated = listings::add(
        &state.db,
        property_id(&id)?,
        &new,
        Some(&actor),
        CollectionMethod::Manual,
    )?;
    Ok(Json(json!(updated)))
}

fn listing_id(raw: &str) -> Result<i64, ApiError> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| Error::NotFound("There is no listing with that number.".into()).into())
}

/// What was seen on a listing on a day. Returns the property the listing is mapped to.
async fn add_observation(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult {
    let actor = require_profile(&state, &headers)?;
    let seen: ObservationInput = from_body(body)?;
    let updated = listings::observe(
        &state.db,
        listing_id(&id)?,
        &seen,
        Some(&actor),
        CollectionMethod::Manual,
    )?;
    Ok(Json(json!(updated)))
}

#[derive(Deserialize)]
struct MoveBody {
    property_id: i64,
    #[serde(default)]
    reason: String,
}

/// Corrects which property a listing is mapped to. Returns the property it now belongs to.
async fn move_listing(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult {
    let actor = require_profile(&state, &headers)?;
    let body: MoveBody = from_body(body)?;
    let moved = listings::move_to(
        &state.db,
        listing_id(&id)?,
        body.property_id,
        &body.reason,
        Some(&actor),
    )?;
    Ok(Json(json!(moved)))
}

/// Runs the same data check as the weekly scan, now. Either profile may do this. Only one run
/// can be in progress at a time.
async fn sync_now(State(state): State<Arc<AppState>>, headers: HeaderMap) -> ApiResult {
    let actor = selected_profile(&state, &headers)?;
    let task = state
        .scan_task()
        .ok_or_else(|| Error::validation("This copy of the app has no data check to run."))?;
    let db = state.db.clone();
    let run = tokio::task::spawn_blocking(move || {
        scheduler::run_now(&db, chrono::Utc::now(), task.as_ref())
    })
    .await
    .map_err(|e| Error::Internal(format!("the data check stopped unexpectedly: {e}")))??;
    let Some(run) = run else {
        return Err(
            Error::validation("A data check is already running. Wait for it to finish.").into(),
        );
    };
    state.db.record_audit(
        actor.as_deref(),
        "sync.manual",
        &format!("run {}: {}", run.id, run.status),
    )?;
    Ok(Json(json!({ "run": run })))
}

async fn static_files(State(state): State<Arc<AppState>>, uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.split('/').any(|seg| seg == "..") {
        return json_error(StatusCode::NOT_FOUND, "There is nothing at this address.");
    }
    let wanted = if path.is_empty() { "index.html" } else { path };
    let found = state.assets.get(wanted).map(|a| (wanted, a)).or_else(|| {
        // Page routes have no file extension; the interface handles them itself.
        let last = wanted.rsplit('/').next().unwrap_or(wanted);
        if last.contains('.') {
            None
        } else {
            state.assets.get("index.html").map(|a| ("index.html", a))
        }
    });
    let Some((name, asset)) = found else {
        return json_error(StatusCode::NOT_FOUND, "There is nothing at this address.");
    };
    let cache = if name.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-store"
    };
    let mut response = (StatusCode::OK, asset.bytes).into_response();
    let headers = response.headers_mut();
    if let Ok(v) = asset.mime.parse() {
        headers.insert(header::CONTENT_TYPE, v);
    }
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static(cache),
    );
    response
}
