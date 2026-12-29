//! Platform-level bootstrap (UC-01): creating tenants, owner users, API keys and demo seed.
//! Only the admin/owner database connection is used here.

use chrono::{Duration, NaiveTime, Utc};
use null_crm_shared::dto::{Role, Tenant, TenantSettings};
use sqlx::PgPool;
use uuid::Uuid;

use crate::crypto::{random_hex, sha256_bytes};
use crate::password::hash_password;

pub const DEMO_PASSWORD: &str = "Demo@12345";

/// Connect to the maintenance database and create `db_name` when it does not exist.
pub async fn ensure_database(admin_pool: &PgPool, db_name: &str) -> Result<bool, String> {
    if db_name.is_empty()
        || !db_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err("نام دیتابیس نامعتبر است".to_string());
    }
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
            .bind(db_name)
            .fetch_one(admin_pool)
            .await
            .map_err(|e| format!("check database: {e}"))?;
    if exists {
        return Ok(false);
    }
    sqlx::query(&format!("CREATE DATABASE \"{db_name}\""))
        .execute(admin_pool)
        .await
        .map_err(|e| format!("create database: {e}"))?;
    Ok(true)
}

pub async fn create_tenant(
    admin_pool: &PgPool,
    name: &str,
    slug: &str,
    vertical: &str,
    settings: &TenantSettings,
) -> Result<Tenant, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err("نام کسب‌وکار باید بین ۱ تا ۱۲۰ کاراکتر باشد".to_string());
    }
    if !matches!(vertical, "clinic" | "real_estate" | "hotel" | "other") {
        return Err("vertical باید یکی از clinic، real_estate، hotel یا other باشد".to_string());
    }
    let slug = slug.trim().to_ascii_lowercase();
    if slug.is_empty()
        || slug.len() > 60
        || !slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err("slug فقط می‌تواند حروف کوچک لاتین، عدد و خط تیره باشد".to_string());
    }
    let id = Uuid::now_v7();
    let settings_json = serde_json::to_value(settings).map_err(|e| e.to_string())?;
    let row: (
        Uuid,
        String,
        String,
        String,
        String,
        serde_json::Value,
        chrono::DateTime<Utc>,
    ) = sqlx::query_as(
        "INSERT INTO tenants (id, name, slug, vertical, timezone, settings, created_at) \
             VALUES ($1, $2, $3, $4, 'Asia/Tehran', $5, now()) \
             RETURNING id, name, slug, vertical, timezone, settings, created_at",
    )
    .bind(id)
    .bind(name)
    .bind(&slug)
    .bind(vertical)
    .bind(&settings_json)
    .fetch_one(admin_pool)
    .await
    .map_err(|e| {
        if crate::db::is_unique_violation(&e) {
            "slug تکراری است (409)".to_string()
        } else {
            format!("create tenant failed: {e}")
        }
    })?;
    Ok(Tenant {
        id: row.0,
        name: row.1,
        slug: row.2,
        vertical: row.3,
        timezone: row.4,
        settings: serde_json::from_value(row.5).unwrap_or_default(),
        created_at: row.6,
    })
}

pub async fn create_user_with_password(
    admin_pool: &PgPool,
    tenant_id: Uuid,
    full_name: &str,
    phone: &str,
    password: &str,
    role: Role,
) -> Result<Uuid, String> {
    if !null_crm_shared::is_valid_phone(phone) {
        return Err("شماره موبایل باید ۱۱ رقم و با ۰۹ شروع شود".to_string());
    }
    if password.chars().count() < 8 {
        return Err("رمز عبور باید حداقل ۸ کاراکتر باشد".to_string());
    }
    let hash = hash_password(password)?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, full_name, phone, password_hash, role, active, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, true, now())",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(full_name.trim())
    .bind(phone)
    .bind(&hash)
    .bind(role.as_str())
    .execute(admin_pool)
    .await
    .map_err(|e| {
        if crate::db::is_unique_violation(&e) {
            "کاربری با این شماره موبایل در این کسب‌وکار وجود دارد (409)".to_string()
        } else {
            format!("create user failed: {e}")
        }
    })?;
    Ok(id)
}

/// Issue a voice-agent API key. Returns `(id, prefix, raw_key)`; the raw key is shown only once.
pub async fn issue_api_key(
    admin_pool: &PgPool,
    cipher: &crate::crypto::FieldCipher,
    tenant_id: Uuid,
    name: &str,
) -> Result<(Uuid, String, String), String> {
    let id = Uuid::now_v7();
    let prefix = random_hex(4);
    let raw_key = format!("nck_{prefix}_{}", random_hex(24));
    let key_hash = sha256_bytes(raw_key.as_bytes());
    let secret_enc = cipher.encrypt_str(&raw_key);
    sqlx::query(
        "INSERT INTO api_keys (id, tenant_id, name, prefix, key_hash, secret_enc, scopes, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, ARRAY['voice_agent'], now())",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(name)
    .bind(&prefix)
    .bind(&key_hash)
    .bind(&secret_enc)
    .execute(admin_pool)
    .await
    .map_err(|e| format!("issue api key failed: {e}"))?;
    Ok((id, prefix, raw_key))
}

pub async fn find_tenant_by_slug(admin_pool: &PgPool, slug: &str) -> Result<Option<Uuid>, String> {
    sqlx::query_scalar("SELECT id FROM tenants WHERE slug = $1")
        .bind(slug)
        .fetch_optional(admin_pool)
        .await
        .map_err(|e| format!("find tenant failed: {e}"))
}

// ---------------------------------------------------------------------------
// Demo seed
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct SeedSummary {
    pub tenants: Vec<(String, Uuid)>,
    pub api_keys: Vec<(String, String)>,
    pub users: Vec<(String, String, String)>,
}

fn weekdays_all() -> [(i32, &'static str, &'static str, bool); 7] {
    [
        (0, "09:00", "13:00", false),
        (1, "09:00", "13:00", false),
        (2, "09:00", "13:00", false),
        (3, "09:00", "13:00", false),
        (4, "09:00", "13:00", false),
        (5, "09:00", "13:00", false),
        (6, "09:00", "13:00", true),
    ]
}

async fn seed_hours(
    pool: &PgPool,
    tenant_id: Uuid,
    resource_id: Uuid,
    with_lunch_break: bool,
) -> Result<(), String> {
    let ranges: Vec<(i32, &str, &str, bool)> = if with_lunch_break {
        vec![
            (0, "09:00", "13:00", false),
            (0, "15:00", "19:00", false),
            (1, "09:00", "13:00", false),
            (1, "15:00", "19:00", false),
            (2, "09:00", "13:00", false),
            (2, "15:00", "19:00", false),
            (3, "09:00", "13:00", false),
            (3, "15:00", "19:00", false),
            (4, "09:00", "13:00", false),
            (4, "15:00", "19:00", false),
            (5, "09:00", "13:00", false),
            (6, "09:00", "13:00", true),
        ]
    } else {
        weekdays_all().into_iter().collect()
    };
    for (weekday, start, end, closed) in ranges {
        let start_t = crate::availability::parse_hhmm(start)
            .unwrap_or(NaiveTime::from_hms_opt(9, 0, 0).unwrap());
        let end_t = crate::availability::parse_hhmm(end)
            .unwrap_or(NaiveTime::from_hms_opt(13, 0, 0).unwrap());
        sqlx::query(
            "INSERT INTO business_hours (id, tenant_id, resource_id, weekday, start_local, end_local, is_closed) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(Uuid::now_v7())
        .bind(tenant_id)
        .bind(resource_id)
        .bind(weekday as i16)
        .bind(start_t)
        .bind(end_t)
        .bind(closed)
        .execute(pool)
        .await
        .map_err(|e| format!("seed hours failed: {e}"))?;
    }
    Ok(())
}

async fn seed_service(
    pool: &PgPool,
    tenant_id: Uuid,
    name: &str,
    duration_min: i32,
    buffer_min: i32,
) -> Result<Uuid, String> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO services (id, tenant_id, name, duration_min, buffer_min, active, created_at) \
         VALUES ($1, $2, $3, $4, $5, true, now())",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(name)
    .bind(duration_min)
    .bind(buffer_min)
    .execute(pool)
    .await
    .map_err(|e| format!("seed service failed: {e}"))?;
    Ok(id)
}

async fn seed_resource(
    pool: &PgPool,
    tenant_id: Uuid,
    name: &str,
    kind: &str,
    service_ids: &[Uuid],
    with_lunch_break: bool,
) -> Result<Uuid, String> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO resources (id, tenant_id, name, kind, service_ids, created_at) \
         VALUES ($1, $2, $3, $4, $5, now())",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(name)
    .bind(kind)
    .bind(service_ids)
    .execute(pool)
    .await
    .map_err(|e| format!("seed resource failed: {e}"))?;
    seed_hours(pool, tenant_id, id, with_lunch_break).await?;
    Ok(id)
}

#[allow(clippy::too_many_arguments)]
async fn seed_lead(
    pool: &PgPool,
    tenant_id: Uuid,
    contact_name: &str,
    phone: &str,
    stage: &str,
    source: &str,
    tags: &[&str],
    value: Option<i64>,
    owner: Option<Uuid>,
    call_id: Option<Uuid>,
) -> Result<Uuid, String> {
    let id = Uuid::now_v7();
    let tags_owned: Vec<String> = tags.iter().map(|t| t.to_string()).collect();
    sqlx::query(
        "INSERT INTO leads (id, tenant_id, contact_name, phone, stage, source, tags, value_estimate, \
            owner_user_id, call_id, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, now(), now())",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(contact_name)
    .bind(phone)
    .bind(stage)
    .bind(source)
    .bind(&tags_owned)
    .bind(value)
    .bind(owner)
    .bind(call_id)
    .execute(pool)
    .await
    .map_err(|e| format!("seed lead failed: {e}"))?;
    Ok(id)
}

#[allow(clippy::too_many_arguments)]
async fn seed_call(
    pool: &PgPool,
    tenant_id: Uuid,
    caller_phone: &str,
    started_at: chrono::DateTime<Utc>,
    duration_sec: i32,
    intent: &str,
    outcome: &str,
    summary: &str,
    lead_id: Option<Uuid>,
) -> Result<Uuid, String> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO calls (id, tenant_id, caller_phone, started_at, duration_sec, intent, outcome, \
            summary, agent_version, lead_id, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'demo-sim-0.1', $9, now())",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(caller_phone)
    .bind(started_at)
    .bind(duration_sec)
    .bind(intent)
    .bind(outcome)
    .bind(summary)
    .bind(lead_id)
    .execute(pool)
    .await
    .map_err(|e| format!("seed call failed: {e}"))?;
    Ok(id)
}

#[allow(clippy::too_many_arguments)]
async fn seed_appointment(
    pool: &PgPool,
    tenant_id: Uuid,
    service_id: Uuid,
    resource_id: Uuid,
    phone: &str,
    first_name: &str,
    start_at: chrono::DateTime<Utc>,
    duration_min: i32,
    status: &str,
    source: &str,
    notes: Option<&str>,
) -> Result<Uuid, String> {
    let id = Uuid::now_v7();
    let end_at = start_at + Duration::minutes(i64::from(duration_min));
    sqlx::query(
        "INSERT INTO appointments (id, tenant_id, service_id, resource_id, customer_phone, \
            customer_first_name, slot, status, source, notes, version, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, tstzrange($7, $8, '[)'), $9, $10, $11, 1, now(), now())",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(service_id)
    .bind(resource_id)
    .bind(phone)
    .bind(first_name)
    .bind(start_at)
    .bind(end_at)
    .bind(status)
    .bind(source)
    .bind(notes)
    .execute(pool)
    .await
    .map_err(|e| format!("seed appointment failed: {e}"))?;
    Ok(id)
}

/// Seed two demo tenants with catalog, staff, leads, calls and appointments (idempotent by slug).
pub async fn seed_demo(
    admin_pool: &PgPool,
    cipher: &crate::crypto::FieldCipher,
    cfg: &crate::config::Config,
) -> Result<SeedSummary, String> {
    let mut summary = SeedSummary::default();
    let today_local = crate::availability::local_date_of(Utc::now());
    let today = crate::availability::tehran_day_start(today_local);
    let at = |h: u32, m: u32| {
        crate::availability::local_to_utc(
            today_local,
            NaiveTime::from_hms_opt(h, m, 0).unwrap_or(NaiveTime::from_hms_opt(9, 0, 0).unwrap()),
        )
    };

    // ------------------------- Tenant 1: clinic -------------------------
    if find_tenant_by_slug(admin_pool, "clinic-demo")
        .await?
        .is_none()
    {
        let tenant = create_tenant(
            admin_pool,
            "کلینیک لبخند",
            "clinic-demo",
            "clinic",
            &TenantSettings::default(),
        )
        .await?;
        let tid = tenant.id;
        let owner = create_user_with_password(
            admin_pool,
            tid,
            "دکتر سارا رضایی",
            "09120000001",
            DEMO_PASSWORD,
            Role::Owner,
        )
        .await?;
        let manager = create_user_with_password(
            admin_pool,
            tid,
            "مریم احمدی",
            "09120000002",
            DEMO_PASSWORD,
            Role::Manager,
        )
        .await?;
        let _staff = create_user_with_password(
            admin_pool,
            tid,
            "نگار کریمی",
            "09120000003",
            DEMO_PASSWORD,
            Role::Staff,
        )
        .await?;
        let _viewer = create_user_with_password(
            admin_pool,
            tid,
            "حساب بازدید",
            "09120000004",
            DEMO_PASSWORD,
            Role::Viewer,
        )
        .await?;

        let s_checkup = seed_service(admin_pool, tid, "معاینه عمومی", 20, 0).await?;
        let s_cleaning = seed_service(admin_pool, tid, "جرم‌گیری", 30, 10).await?;
        let s_root = seed_service(admin_pool, tid, "عصب‌کشی", 60, 15).await?;
        let s_implant = seed_service(admin_pool, tid, "مشاوره ایمپلنت", 45, 0).await?;

        let r_dr = seed_resource(
            admin_pool,
            tid,
            "دکتر سارا رضایی",
            "person",
            &[s_checkup, s_cleaning, s_root, s_implant],
            true,
        )
        .await?;
        let r_dr2 = seed_resource(
            admin_pool,
            tid,
            "دکتر امیر محمدی",
            "person",
            &[s_checkup, s_cleaning, s_root],
            true,
        )
        .await?;
        let _r_room = seed_resource(
            admin_pool,
            tid,
            "اتاق درمان ۱",
            "room",
            &[s_cleaning, s_root],
            true,
        )
        .await?;

        let now = Utc::now();
        let call1 = seed_call(
            admin_pool,
            tid,
            "09151110011",
            now - Duration::minutes(52),
            132,
            "نوبت معاینه",
            "booked",
            "تماس‌گیرنده برای معاینه عمومی نوبت گرفت.",
            None,
        )
        .await?;
        let call2 = seed_call(
            admin_pool,
            tid,
            "09151110012",
            now - Duration::minutes(38),
            95,
            "هزینه جرم‌گیری",
            "lead_created",
            "سؤال درباره هزینه جرم‌گیری؛ علاقه‌مند به هماهنگی بعدی.",
            None,
        )
        .await?;
        let _call3 = seed_call(
            admin_pool,
            tid,
            "09151110013",
            now - Duration::minutes(24),
            48,
            "درد شدید دندان",
            "transferred",
            "درد شدید دندان؛ نیاز به صحبت با پذیرش.",
            None,
        )
        .await?;
        let _call4 = seed_call(
            admin_pool,
            tid,
            "09151110014",
            now - Duration::minutes(12),
            20,
            "ساعات کاری",
            "faq",
            "ساعات کاری کلینیک پرسیده شد.",
            None,
        )
        .await?;
        let _call5 = seed_call(
            admin_pool,
            tid,
            "09151110015",
            now - Duration::minutes(4),
            0,
            "تماس بی‌پاسخ",
            "missed",
            "تماس در ساعات شلوغی پاسخ داده نشد.",
            None,
        )
        .await?;

        let lead1 = seed_lead(
            admin_pool,
            tid,
            "زهرا موسوی",
            "09151110021",
            "new",
            "voice_call",
            &["جرم‌گیری"],
            Some(2_500_000),
            Some(owner),
            Some(call2),
        )
        .await?;
        let _lead2 = seed_lead(
            admin_pool,
            tid,
            "محمد حسینی",
            "09151110022",
            "contacted",
            "manual",
            &["معاینه"],
            Some(1_200_000),
            Some(manager),
            None,
        )
        .await?;
        let _lead3 = seed_lead(
            admin_pool,
            tid,
            "فاطمه کریمی",
            "09151110023",
            "qualified",
            "voice_call",
            &["ایمپلنت", "اولویت بالا"],
            Some(35_000_000),
            Some(owner),
            None,
        )
        .await?;
        let _lead4 = seed_lead(
            admin_pool,
            tid,
            "رضا محمدی",
            "09151110024",
            "won",
            "manual",
            &["عصب‌کشی"],
            Some(8_000_000),
            Some(owner),
            None,
        )
        .await?;
        let _lead5 = seed_lead(
            admin_pool,
            tid,
            "سارا نوری",
            "09151110025",
            "new",
            "manual",
            &["مشاوره"],
            None,
            Some(manager),
            None,
        )
        .await?;
        let _lead6 = seed_lead(
            admin_pool,
            tid,
            "امیر جعفری",
            "09151110026",
            "lost",
            "import",
            &["پیگیری نشده"],
            Some(900_000),
            None,
            None,
        )
        .await?;

        let _a1 = seed_appointment(
            admin_pool,
            tid,
            s_checkup,
            r_dr,
            "09151110031",
            "زهرا",
            at(10, 0),
            20,
            "confirmed",
            "staff",
            Some("نوبت حضوری"),
        )
        .await?;
        let _a2 = seed_appointment(
            admin_pool,
            tid,
            s_cleaning,
            r_dr2,
            "09151110032",
            "محمد",
            at(11, 0),
            30,
            "confirmed",
            "staff",
            None,
        )
        .await?;
        let _a3 = seed_appointment(
            admin_pool,
            tid,
            s_implant,
            r_dr,
            "09151110033",
            "فاطمه",
            at(17, 0),
            45,
            "pending_identity",
            "voice_agent",
            Some("رزرو از تماس صوتی"),
        )
        .await?;

        // Link a lead to the first call for demo timeline.
        sqlx::query("UPDATE leads SET call_id = $2 WHERE id = $1")
            .bind(lead1)
            .bind(call1)
            .execute(admin_pool)
            .await
            .map_err(|e| format!("link lead call: {e}"))?;

        let (_, prefix, raw_key) = issue_api_key(admin_pool, cipher, tid, "دستیار صوتی").await?;
        summary.tenants.push((tenant.slug.clone(), tid));
        summary
            .api_keys
            .push((format!("clinic-demo ({prefix})"), raw_key));
        for (name, phone, role) in [
            ("دکتر سارا رضایی", "09120000001", "owner"),
            ("مریم احمدی", "09120000002", "manager"),
            ("نگار کریمی", "09120000003", "staff"),
            ("حساب بازدید", "09120000004", "viewer"),
        ] {
            summary
                .users
                .push((name.to_string(), phone.to_string(), role.to_string()));
        }
    }

    // ------------------------- Tenant 2: real estate -------------------------
    if find_tenant_by_slug(admin_pool, "real-estate-demo")
        .await?
        .is_none()
    {
        let tenant = create_tenant(
            admin_pool,
            "املاک آفتاب",
            "real-estate-demo",
            "real_estate",
            &TenantSettings::default(),
        )
        .await?;
        let tid = tenant.id;
        let owner = create_user_with_password(
            admin_pool,
            tid,
            "علی گلستانی",
            "09120000011",
            DEMO_PASSWORD,
            Role::Owner,
        )
        .await?;
        let manager = create_user_with_password(
            admin_pool,
            tid,
            "الهام نوری",
            "09120000012",
            DEMO_PASSWORD,
            Role::Manager,
        )
        .await?;

        let s_visit = seed_service(admin_pool, tid, "بازدید ملک", 30, 0).await?;
        let s_consult = seed_service(admin_pool, tid, "مشاوره خرید", 45, 0).await?;
        let s_contract = seed_service(admin_pool, tid, "امضای قرارداد", 60, 15).await?;

        let r_ali = seed_resource(
            admin_pool,
            tid,
            "علی گلستانی",
            "person",
            &[s_visit, s_consult, s_contract],
            false,
        )
        .await?;
        let r_elham = seed_resource(
            admin_pool,
            tid,
            "الهام نوری",
            "person",
            &[s_visit, s_consult],
            false,
        )
        .await?;
        let _r_room =
            seed_resource(admin_pool, tid, "اتاق جلسه", "room", &[s_contract], false).await?;

        let now = Utc::now();
        let _c1 = seed_call(
            admin_pool,
            tid,
            "09152220011",
            now - Duration::minutes(44),
            210,
            "خرید آپارتمان",
            "booked",
            "متقاضی خرید آپارتمان ۹۰ متری؛ جلسه بازدید هماهنگ شد.",
            None,
        )
        .await?;
        let _c2 = seed_call(
            admin_pool,
            tid,
            "09152220012",
            now - Duration::minutes(26),
            80,
            "فروش ملک",
            "lead_created",
            "مالک برای فروش واحد خود تماس گرفت.",
            None,
        )
        .await?;
        let _c3 = seed_call(
            admin_pool,
            tid,
            "09152220013",
            now - Duration::minutes(7),
            0,
            "تماس بی‌پاسخ",
            "missed",
            "تماس پاسخ داده نشد.",
            None,
        )
        .await?;

        let _l1 = seed_lead(
            admin_pool,
            tid,
            "سپیده رحیمی",
            "09152220021",
            "new",
            "voice_call",
            &["خرید", "آپارتمان"],
            Some(4_500_000_000),
            Some(manager),
            None,
        )
        .await?;
        let _l2 = seed_lead(
            admin_pool,
            tid,
            "کاوه تهرانی",
            "09152220022",
            "qualified",
            "manual",
            &["فروش", "ویلا"],
            Some(12_000_000_000),
            Some(owner),
            None,
        )
        .await?;
        let _l3 = seed_lead(
            admin_pool,
            tid,
            "مینا شعبانی",
            "09152220023",
            "contacted",
            "voice_call",
            &["اجاره"],
            Some(60_000_000),
            Some(manager),
            None,
        )
        .await?;

        let _a1 = seed_appointment(
            admin_pool,
            tid,
            s_visit,
            r_ali,
            "09152220031",
            "سپیده",
            at(11, 0),
            30,
            "confirmed",
            "staff",
            Some("بازدید آپارتمان سعادت‌آباد"),
        )
        .await?;
        let _a2 = seed_appointment(
            admin_pool,
            tid,
            s_consult,
            r_elham,
            "09152220032",
            "مینا",
            at(16, 0),
            45,
            "confirmed",
            "staff",
            None,
        )
        .await?;

        let (_, prefix, raw_key) = issue_api_key(admin_pool, cipher, tid, "دستیار صوتی").await?;
        summary.tenants.push((tenant.slug.clone(), tid));
        summary
            .api_keys
            .push((format!("real-estate-demo ({prefix})"), raw_key));
        for (name, phone, role) in [
            ("علی گلستانی", "09120000011", "owner"),
            ("الهام نوری", "09120000012", "manager"),
        ] {
            summary
                .users
                .push((name.to_string(), phone.to_string(), role.to_string()));
        }
    }

    let _ = (cfg, today);
    Ok(summary)
}
