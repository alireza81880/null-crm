//! Data-transfer objects mirroring `openapi-spec.yaml` (Null CRM API v0.1).
//!
//! All timestamps are UTC `DateTime<Utc>` serialized as RFC 3339.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Enums / constants
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    Manager,
    Staff,
    Viewer,
}

impl Role {
    pub fn as_str(&self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Manager => "manager",
            Role::Staff => "staff",
            Role::Viewer => "viewer",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "owner" => Some(Role::Owner),
            "manager" => Some(Role::Manager),
            "staff" => Some(Role::Staff),
            "viewer" => Some(Role::Viewer),
            _ => None,
        }
    }
    pub fn can_manage_users(&self) -> bool {
        matches!(self, Role::Owner | Role::Manager)
    }
    pub fn can_manage_tenant(&self) -> bool {
        matches!(self, Role::Owner)
    }
    pub fn can_write(&self) -> bool {
        matches!(self, Role::Owner | Role::Manager | Role::Staff)
    }
    pub fn can_view_audit(&self) -> bool {
        matches!(self, Role::Owner | Role::Manager)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeadStage {
    New,
    Contacted,
    Qualified,
    Won,
    Lost,
}

impl LeadStage {
    pub fn as_str(&self) -> &'static str {
        match self {
            LeadStage::New => "new",
            LeadStage::Contacted => "contacted",
            LeadStage::Qualified => "qualified",
            LeadStage::Won => "won",
            LeadStage::Lost => "lost",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "new" => Some(LeadStage::New),
            "contacted" => Some(LeadStage::Contacted),
            "qualified" => Some(LeadStage::Qualified),
            "won" => Some(LeadStage::Won),
            "lost" => Some(LeadStage::Lost),
            _ => None,
        }
    }
    pub const ALL: [LeadStage; 5] = [
        LeadStage::New,
        LeadStage::Contacted,
        LeadStage::Qualified,
        LeadStage::Won,
        LeadStage::Lost,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeadSource {
    VoiceCall,
    Manual,
    Import,
}

impl LeadSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            LeadSource::VoiceCall => "voice_call",
            LeadSource::Manual => "manual",
            LeadSource::Import => "import",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "voice_call" => Some(LeadSource::VoiceCall),
            "manual" => Some(LeadSource::Manual),
            "import" => Some(LeadSource::Import),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppointmentStatus {
    PendingIdentity,
    Confirmed,
    Completed,
    Cancelled,
    NoShow,
}

impl AppointmentStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            AppointmentStatus::PendingIdentity => "pending_identity",
            AppointmentStatus::Confirmed => "confirmed",
            AppointmentStatus::Completed => "completed",
            AppointmentStatus::Cancelled => "cancelled",
            AppointmentStatus::NoShow => "no_show",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending_identity" => Some(AppointmentStatus::PendingIdentity),
            "confirmed" => Some(AppointmentStatus::Confirmed),
            "completed" => Some(AppointmentStatus::Completed),
            "cancelled" => Some(AppointmentStatus::Cancelled),
            "no_show" => Some(AppointmentStatus::NoShow),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallOutcome {
    Booked,
    LeadCreated,
    Transferred,
    Faq,
    Missed,
    Other,
}

impl CallOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            CallOutcome::Booked => "booked",
            CallOutcome::LeadCreated => "lead_created",
            CallOutcome::Transferred => "transferred",
            CallOutcome::Faq => "faq",
            CallOutcome::Missed => "missed",
            CallOutcome::Other => "other",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "booked" => Some(CallOutcome::Booked),
            "lead_created" => Some(CallOutcome::LeadCreated),
            "transferred" => Some(CallOutcome::Transferred),
            "faq" => Some(CallOutcome::Faq),
            "missed" => Some(CallOutcome::Missed),
            "other" => Some(CallOutcome::Other),
            _ => None,
        }
    }
    /// Outcomes counted as "اقدام ثبت‌شده" for the conversion KPI.
    pub fn is_action(&self) -> bool {
        matches!(
            self,
            CallOutcome::Booked | CallOutcome::LeadCreated | CallOutcome::Transferred
        )
    }
}

pub const SERVICE_DURATIONS: [i32; 5] = [15, 20, 30, 45, 60];
pub const WEBHOOK_EVENTS: [&str; 6] = [
    "lead.created",
    "lead.stage_changed",
    "appointment.created",
    "appointment.confirmed",
    "appointment.cancelled",
    "call.created",
];

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Problem {
    #[serde(rename = "type")]
    pub type_: String,
    pub title: String,
    pub status: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
}

// ---------------------------------------------------------------------------
// Auth / users / tenant
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct User {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub full_name: String,
    pub phone: String,
    pub role: Role,
    pub active: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoginRequest {
    pub phone: String,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TokenPair {
    pub access_token: String,
    pub expires_in: i64,
    pub token_type: String,
    pub user: User,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserCreate {
    pub full_name: String,
    pub phone: String,
    pub password: String,
    pub role: Role,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TenantSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sms_sender: Option<String>,
    #[serde(default = "default_reminder_hours")]
    pub reminder_hours_before: i32,
}

fn default_reminder_hours() -> i32 {
    24
}

impl Default for TenantSettings {
    fn default() -> Self {
        Self {
            sms_sender: None,
            reminder_hours_before: 24,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tenant {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    pub vertical: String,
    pub timezone: String,
    pub settings: TenantSettings,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TenantUpdate {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub settings: Option<TenantSettingsPatch>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TenantSettingsPatch {
    #[serde(default)]
    pub sms_sender: Option<String>,
    #[serde(default)]
    pub reminder_hours_before: Option<i32>,
}

// ---------------------------------------------------------------------------
// Leads
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lead {
    pub id: Uuid,
    pub contact_name: Option<String>,
    pub phone: String,
    pub stage: LeadStage,
    pub source: LeadSource,
    pub tags: Vec<String>,
    pub value_estimate: Option<i64>,
    pub owner_user_id: Option<Uuid>,
    pub call_id: Option<Uuid>,
    pub appointment_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeadCreate {
    #[serde(default)]
    pub contact_name: Option<String>,
    pub phone: String,
    pub source: LeadSource,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub value_estimate: Option<i64>,
    #[serde(default)]
    pub call_id: Option<Uuid>,
}

fn deserialize_double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LeadUpdate {
    #[serde(default)]
    pub contact_name: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub value_estimate: Option<i64>,
    /// `None` = field absent, `Some(None)` = explicit null (clear), `Some(Some(id))` = set.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub owner_user_id: Option<Option<Uuid>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub id: Uuid,
    pub body: String,
    pub author_user_id: Uuid,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineItem {
    pub kind: String,
    pub at: DateTime<Utc>,
    pub title: String,
    pub ref_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeadPage {
    pub data: Vec<Lead>,
    pub next_cursor: Option<String>,
}

// ---------------------------------------------------------------------------
// Catalog
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Service {
    pub id: Uuid,
    pub name: String,
    pub duration_min: i32,
    pub buffer_min: i32,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServiceCreate {
    pub name: String,
    pub duration_min: i32,
    #[serde(default)]
    pub buffer_min: i32,
    #[serde(default = "default_true")]
    pub active: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Resource {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub service_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResourceCreate {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub service_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BusinessHour {
    pub weekday: i32,
    pub start_local: String,
    pub end_local: String,
    #[serde(default)]
    pub is_closed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub start_at: DateTime<Utc>,
    pub end_at: DateTime<Utc>,
    pub resource_id: Uuid,
    pub available: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AvailabilityResponse {
    pub date: String,
    pub jalali_date: String,
    pub slots: Vec<Slot>,
}

// ---------------------------------------------------------------------------
// Appointments
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Appointment {
    pub id: Uuid,
    pub service_id: Uuid,
    pub resource_id: Uuid,
    pub customer_phone: String,
    pub customer_first_name: Option<String>,
    pub customer_last_name: Option<String>,
    pub national_id_masked: Option<String>,
    pub start_at: DateTime<Utc>,
    pub end_at: DateTime<Utc>,
    pub status: AppointmentStatus,
    pub source: String,
    pub notes: Option<String>,
    pub version: i32,
    pub identity_completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppointmentCreate {
    pub service_id: Uuid,
    #[serde(default)]
    pub resource_id: Option<Uuid>,
    pub customer_phone: String,
    #[serde(default)]
    pub customer_first_name: Option<String>,
    #[serde(default)]
    pub start_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub jalali_date: Option<String>,
    #[serde(default)]
    pub time_local: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub customer_last_name: Option<String>,
    #[serde(default)]
    pub national_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppointmentUpdate {
    pub version: i32,
    #[serde(default)]
    pub start_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub resource_id: Option<Uuid>,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppointmentPage {
    pub data: Vec<Appointment>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublicIdentityInfo {
    pub business_name: String,
    pub service_name: String,
    pub jalali_date: String,
    pub time_local: String,
    pub first_name: Option<String>,
    pub status: AppointmentStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdentitySubmit {
    pub last_name: String,
    pub national_id: String,
    pub consent: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdentityResult {
    pub status: String,
    pub jalali_date: String,
    pub time_local: String,
}

// ---------------------------------------------------------------------------
// Calls / events / stats / audit / webhooks
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub id: Uuid,
    pub caller_phone: String,
    pub started_at: DateTime<Utc>,
    pub duration_sec: Option<i32>,
    pub intent: Option<String>,
    pub outcome: CallOutcome,
    pub summary: Option<String>,
    pub agent_version: Option<String>,
    pub lead_id: Option<Uuid>,
    pub appointment_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallCreate {
    pub caller_phone: String,
    pub started_at: DateTime<Utc>,
    #[serde(default)]
    pub duration_sec: Option<i32>,
    #[serde(default)]
    pub intent: Option<String>,
    pub outcome: CallOutcome,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub agent_version: Option<String>,
    #[serde(default)]
    pub lead_id: Option<Uuid>,
    #[serde(default)]
    pub appointment_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallPage {
    pub data: Vec<Call>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventEnvelope {
    pub event: String,
    pub at: DateTime<Utc>,
    pub data: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntentCount {
    pub intent: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatsOverview {
    pub range: String,
    pub calls_total: i64,
    pub calls_missed: i64,
    pub appointments_created: i64,
    pub appointments_confirmed: i64,
    pub leads_new: i64,
    pub conversion_rate: f64,
    pub no_show_rate: f64,
    pub top_intents: Vec<IntentCount>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: Uuid,
    pub at: DateTime<Utc>,
    pub actor_type: String,
    pub actor_id: Option<Uuid>,
    pub action: String,
    pub entity: String,
    pub entity_id: Option<Uuid>,
    pub diff: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditPage {
    pub data: Vec<AuditEntry>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Webhook {
    pub id: Uuid,
    pub url: String,
    pub events: Vec<String>,
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebhookCreate {
    pub url: String,
    pub events: Vec<String>,
}

/// Helper used by tests and UI formatting: parse `YYYY-MM-DD`.
pub fn parse_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}
