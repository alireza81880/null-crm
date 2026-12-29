# Architecture — Null CRM v0.1
الگوی کلان: Modular Monolith با Rust + PostgreSQL مشترک با Row-Level Security.
اصل حاکم: «قرارداد اول» — openapi-spec.yaml مرجع است؛ سرور و UI هر دو به آن وفادار می‌مانند.

## ۱. تصمیم‌های استک (ADR خلاصه)
| تصمیم | انتخاب | دلیل |
|---|---|---|
| وب‌فریم‌ورک | axum 0.8.x + tokio | استاندارد اکوسیستم، tower middleware، SSE ساده |
| دیتابیس | PostgreSQL 16 + SQLx 0.8 (compile-time checked) | RLS، tstzrange برای اسلات، بدون ORM سنگین |
| UI | Dioxus 0.7 (desktop + web) | یک کدبیس Rust؛ وب‌ویو = RTL/فارسی بی‌نقص + CSS/Tailwind برای UI خفن |
| تقویم | icu_calendar (ICU4X) + time | تبدیل دقیق جلالی↔میلادی، نگه‌داری Unicode |
| احراز | jsonwebtoken (HS256→EdDSA در فاز ۲) + argon2 | سبک و کافی برای MVP |
| رمزنگاری فیلد | aes-gcm (AES-256-GCM) | کد ملی at-rest |
| شناسه‌ها | UUIDv7 (crate uuid, feature v7) | ترتیب زمانی، ایندکس‌پذیر |
| مستندسازی API | utoipa (تولید از کد) + diff با YAML قرارداد | جلوگیری از drift |
| لاگ | tracing + tracing-subscriber (JSON) | trace_id سرتاسری |

## ۲. ساختار Workspace
```text
null-crm/
├─ crates/
│  ├─ server/        # axum: routes, extractors, services, repos (sqlx), jobs
│  │  ├─ migrations/
│  │  └─ src/bin/demo-sim.rs   # شبیه‌ساز تماس برای دمو (بعداً جای آن آداپتور صوتی واقعی)
│  ├─ ui/            # Dioxus: pages, components, theme, api-client, sse
│  └─ shared/        # DTOهای serde مشترک + قواعد جلالی + ثابت‌های enum
├─ docs/             # همین بسته مستندات
├─ docker-compose.yml  # postgres + server + caddy
└─ .github/workflows/ci.yml
```

## ۳. نمای زمینه (C4-Context)
```mermaid
flowchart LR
  C[مشتری تماس‌گیرنده] -->|تماس تلفنی| VA[دستیار صوتی Null]
  VA -->|REST + API Key + HMAC| API[Null CRM API - Rust/axum]
  STAFF[پذیرش/مدیر] -->|Dioxus Desktop/Web| API
  API --> PG[(PostgreSQL 16 + RLS)]
  API -->|صف ارسال| SMS[آداپتور پیامک - سندباکس MCI]
  SMS -->|لینک یک‌بارمصرف| C
  C -->|فرم عمومی هویت| API
  API -->|SSE زنده| STAFF
  API -->|Webhook + HMAC| EXT[سامانه‌های ثالث - فاز ۲]
```

## ۴. چندمستاجری (مهم‌ترین بخش)
مدل: Pool (دیتابیس و اسکیمای مشترک) + ستون tenant_id روی همه جداول دامنه + RLS.
گزینه‌های ردشده: DB-per-tenant (هزینه عملیاتی بالا برای CRM رایگان)، Schema-per-tenant (مهاجرت‌ها سخت).

قواعد الزامی:
1. tenant_id فقط از JWT (claim: tid) یا API Key استخراج می‌شود. هدر/بدنه کلاینت هرگز منبع نیست.
2. هر تراکنش دامنه: BEGIN → SET LOCAL app.tenant_id = '<uuid>' → کوئری‌ها → COMMIT.
   (SET LOCAL فقط تا پایان تراکنش زنده است؛ با pool connection نشت نمی‌کند.)
3. نقش اپلیکیشن NOSUPERUSER و NOBYPASSRLS؛ روی همه جداول دامنه FORCE ROW LEVEL SECURITY.
4. Policy مرجع (برای پیاده‌سازی خودت):
```sql
ALTER TABLE leads ENABLE ROW LEVEL SECURITY;
ALTER TABLE leads FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON leads
  USING (tenant_id = current_setting('app.tenant_id')::uuid)
  WITH CHECK (tenant_id = current_setting('app.tenant_id')::uuid);
```
5. Jobهای پس‌زمینه (یادآور/وب‌هوک) روی Tenantها حلقه می‌زنند و برای هرکدام context جدا SET می‌کنند؛
   نقش جداگانه با دسترسی فراتنانتی نداریم.
6. تست اجباری tests/isolation.rs: دو Tenant می‌سازد، با توکن A همه endpointها را برای رکوردهای B
   می‌خواند/می‌نویسد → انتظار 404/403 (نه 200). هر PR که repo/migration را لمس کند باید این تست را پاس کند.

## ۵. مدل داده (ERD مرجع)
```mermaid
erDiagram
  TENANT ||--o{ USER : has
  TENANT ||--o{ API_KEY : has
  TENANT ||--o{ LEAD : has
  TENANT ||--o{ SERVICE : has
  TENANT ||--o{ RESOURCE : has
  TENANT ||--o{ APPOINTMENT : has
  TENANT ||--o{ CALL : has
  TENANT ||--o{ AUDIT_LOG : has
  TENANT ||--o{ WEBHOOK : has
  LEAD ||--o{ LEAD_NOTE : has
  RESOURCE ||--o{ BUSINESS_HOUR : has
  APPOINTMENT ||--o| IDENTITY_TOKEN : has
  LEAD }o--o| CALL : "source"
  LEAD }o--o| APPOINTMENT : converts
  APPOINTMENT }o--|| SERVICE : of
  APPOINTMENT }o--|| RESOURCE : on
```
نکات ستونی (همه جداول دامنه: id uuid PK default uuidv7، tenant_id uuid NOT NULL، created_at timestamptz):
- users: phone (unique per tenant), password_hash, full_name, role, active
- api_keys: key_hash (sha256), prefix (نمایشی ۸ کاراکتر), scopes, revoked_at — کلید خام فقط یک‌بار نمایش
- leads: stage, source, phone, contact_name, tags text[], value_estimate bigint NULL, owner_user_id NULL, call_id NULL, appointment_id NULL, updated_at
- services: name, duration_min (15|20|30|45|60), buffer_min default 0, active
- resources: name, kind (person|room), service_ids uuid[]
- business_hours: resource_id, weekday smallint (0=شنبه … 6=جمعه), start_local time, end_local time, is_closed bool
- appointments: service_id, resource_id, customer_phone, first_name NULL, last_name_enc bytea NULL,
  national_id_enc bytea NULL, national_id_last4 char(4) NULL, slot tstzrange NOT NULL,
  status, source (staff|voice_agent), notes, version int default 1, identity_completed_at NULL
- calls: caller_phone, started_at, duration_sec, intent, outcome, summary, agent_version, lead_id NULL, appointment_id NULL
- identity_tokens: appointment_id, token_hash (sha256), expires_at (۱۵ دقیقه), used_at NULL
- idempotency_keys: key, endpoint, response_status, response_body jsonb, expires_at (۲۴ ساعت) — unique(tenant_id, key, endpoint)
- audit_log: actor_type (user|service|system), actor_id, action, entity, entity_id, diff jsonb
- webhooks: url, events text[], secret_enc, active

ضدتداخل رزرو (قلب نوبت‌دهی) — نیازمند extension btree_gist:
```sql
ALTER TABLE appointments ADD CONSTRAINT no_overlap
  EXCLUDE USING gist (
    tenant_id WITH =,
    resource_id WITH =,
    slot WITH &&
  ) WHERE (status NOT IN ('cancelled'));
```
رفتار: درخواست دوم هم‌زمان → خطای 23P01 → پاسخ 409 با code=slot_taken و پیشنهاد ۳ اسلات جایگزین.

## ۶. زمان و تقویم جلالی
- ذخیره و API: همیشه UTC (timestamptz / RFC3339). منطقه زمانی کسب‌وکار: Asia/Tehran.
- ورودی راحتی برای دستیار صوتی: jalali_date=1405-10-12 + time_local=10:30 → سرور با ICU4X تبدیل می‌کند.
- UI: هفته از شنبه؛ نام ماه‌های جلالی؛ ارقام فارسی با Vazirmatn FD؛ امروز = ring هایلایت.
- ساعت کاری به وقت محلی ذخیره (time) و در محاسبه اسلات با tz ترکیب می‌شود (DST ایران حذف شده ولی کتابخانه هندل می‌کند).

## ۷. احراز هویت و امنیت سرویس
JWT دسترسی (۱۵ دقیقه): claims = sub (user_id), tid (tenant_id), role, exp, jti.
Refresh: کوکی httpOnly+Secure+SameSite=Lax (وب) / keyring OS (دسکتاپ)؛ چرخشی با تشخیص استفاده مجدد → ابطال خانواده توکن.
argon2id: m=64MiB, t=3, p=1.

احراز دستیار صوتی (service-to-service):
- هدر X-Api-Key: کلید per-tenant (هش‌شده در DB)
- هدر X-Null-Timestamp: unix seconds؛ پنجره مجاز ±۳۰۰ ثانیه
- هدر X-Null-Signature: HMAC-SHA256(secret, canonical)
- canonical = METHOD + "\n" + PATH + "\n" + X-Null-Timestamp + "\n" + SHA256(body)
- مقایسه constant-time؛ خطا → 401 problem+json بدون افشای دلیل دقیق.

سایر: Rate-limit (login: 10/min/IP، public identity: 5/min/IP و 3 تلاش/توکن)؛
کد ملی: checksum ایران (۱۰ رقم؛ رقم کنترل از وزن‌های ۱۰..۲ روی ۹ رقم، mod 11: r<2 → check=r وگرنه 11-r)؛
ملی/نام‌خانوادگی AES-256-GCM با کلید از ENV (فاز ۲: KMS)؛ ماسک در همه پاسخ‌ها به‌جز owner با endpoint صریح.

## ۸. توالی کلیدی — رزرو صوتی + هویت پیامکی
```mermaid
sequenceDiagram
  participant C as مشتری
  participant VA as دستیار صوتی
  participant API as CRM API
  participant DB as Postgres(RLS)
  participant S as پیامک
  C->>VA: «فردا ساعت ۱۰ نوبت می‌خوام»
  VA->>API: GET /availability?jalali_date=...&service_id=...
  API->>DB: اسلات‌های آزاد (SET LOCAL tenant)
  VA->>API: POST /appointments (Idempotency-Key, phone, first_name)
  API->>DB: INSERT slot (EXCLUDE against overlap)
  API-->>VA: 201 status=pending_identity
  API->>S: لینک یک‌بارمصرف (TTL 15m)
  S-->>C: SMS حاوی لینک فرم
  C->>API: POST /public/identity/{token} (last_name, national_id, consent)
  API->>DB: رمزنگاری + status=confirmed + used_at
  API-->>C: صفحه تأیید نهایی
  API--)پذیرش: SSE appointment.confirmed (زنده روی تقویم)
```

## ۹. رویدادهای زنده (SSE)
GET /events?access_token=JWTکوتاه (EventSource هدر نمی‌گیرد؛ توکن ۱۵دقیقه‌ای، تک‌مصرف در handshake).
پیاده‌سازی: tokio::broadcast per-tenant درون سرور؛ envelope = {event, at, data:{id,…حداقلی}}.
رویدادها PII ندارند؛ UI پس از دریافت، رکورد را با REST می‌خواند. قطع اتصال → reconnect با backoff (۱،۲،۵،۱۰s).

## ۱۰. خطاها و Idempotency
همه خطاها application/problem+json (RFC 7807): type, title, status, detail, code, trace_id.
کدهای دامنه: tenant_mismatch, slot_taken, invalid_national_id, token_expired, token_used,
duplicate_phone, rate_limited, signature_invalid, version_conflict.
Idempotency-Key روی POSTهای appointments/leads/calls: پاسخ اول ۲۴h کش می‌شود؛ بدنه متفاوت با همان کلید → 422.
ویرایش نوبت با version (Optimistic Lock): PATCH بدون version منطبق → 409 version_conflict.

## ۱۱. Jobهای پس‌زمینه
| Job | تریگر | رفتار |
|---|---|---|
| reminder_sms | هر ۵ دقیقه | نوبت‌های confirmed با فاصله ۲۴h (تنظیم tenant) → صف SMS |
| webhook_delivery | رویداد | ۵ تلاش: ۱۰s، ۱m، ۱۰m، ۱h، ۶h؛ امضای HMAC مثل ورودی |
| token_cleanup | ساعتی | حذف توکن‌ها و idempotencyهای منقضی |
صف: جدول jobs در Postgres (SKIP LOCKED) — بدون Redis در MVP.

## ۱۲. استقرار و عملیات
docker-compose: caddy (TLS خودکار) → server:8080 → postgres:5432 (volume).
VPS پایلوت: 2vCPU/4GB/40GB NVMe (هدف NFR-01 روی همین سایز سنجیده می‌شود).
بکاپ: pg_dump شبانه + رمزنگاری age + آپلود خارج از سرور؛ تست restore ماهانه.
مشاهده‌پذیری: /healthz (زنده‌بودن)، /readyz (اتصال DB)، لاگ JSON با trace_id، متریک Prometheus در فاز ۲.

## ۱۳. استراتژی تست
- Unit: قواعد دامنه (اسلات، checksum، تبدیل جلالی) در shared/server
- Integration: testcontainers (Postgres واقعی) برای repoها + RLS
- Contract: تست‌های HTTP مطابق نمونه‌های openapi-spec.yaml
- isolation.rs: گیت اجباری CI (بخش ۴)
- Load: oha/k6 سناریوی ۵۰ RPS مخلوط → گزارش p95 برای بنچمارک همراه اول