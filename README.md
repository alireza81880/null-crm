# Null CRM

**CRM سبک، رایگان و چندمستأجره با Rust + دستیار صوتی — هر تماس ورودی به یک «اقدام ثبت‌شده» تبدیل می‌شود: نوبت، سرنخ یا انتقال به اپراتور.**

<p dir="rtl">
<a href="https://github.com/alireza81880/null-crm"><img alt="GitHub" src="https://img.shields.io/badge/GitHub-alireza81880%2Fnull--crm-181717?logo=github&logoColor=white"></a>
<img alt="Rust" src="https://img.shields.io/badge/Rust-1.87%2B-dea584?logo=rust&logoColor=black">
<img alt="axum" src="https://img.shields.io/badge/axum-0.8-5B8CFF">
<img alt="PostgreSQL" src="https://img.shields.io/badge/PostgreSQL-16%20%C2%B7%20RLS-336791?logo=postgresql&logoColor=white">
<img alt="Dioxus" src="https://img.shields.io/badge/Dioxus-0.7-A78BFA">
<img alt="Tests" src="https://img.shields.io/badge/tests-83%20passing-34D399">
<img alt="License" src="https://img.shields.io/badge/license-MIT-22D3EE">
</p>

> محصول **Null Team** برای ارائه به مرکز تحقیق و نوآوری همراه اول.
> قرارداد API: [`openapi-spec.yaml`](openapi-spec.yaml) · معماری: [`architecture.md`](architecture.md) · محصول: [`prd.md`](prd.md)

---

## چرا Null CRM؟

CRMهای سنتی برای تیم‌های فروش بزرگ ساخته شده‌اند؛ کلینیک‌ها، دفترهای املاک و هتل‌ها نه تیم فروش بزرگ دارند، نه حوصله پیکربندی ماه‌ها. آن‌ها به چیزی نیاز دارند که همراه **دستیار صوتی** بیاید، در چند دقیقه راه بیفتد و هر تماس را به نتیجه برساند.

Null CRM این شکاف را پر می‌کند:

- **رایگان، کنار سرویس صوتی** — کسب‌وکار به‌جای یک FAQ تلفنی، یک CRM زنده دارد که از تماس تا نوبت و تأیید هویت را ثبت می‌کند.
- **چندمستأجره از روز اول** — هر کسب‌وکار (Tenant) داده‌اش را در PostgreSQL با **Row-Level Security** جدا می‌کند؛ نه فقط در کد، بلکه با `FORCE ROW LEVEL SECURITY` و نقش `NOSUPERUSER`/`NOBYPASSRLS` در لایه دیتابیس.
- **حریم خصوصی کد ملی** — نام خانوادگی و کد ملی هرگز از کانال صوتی گرفته نمی‌شود؛ پس از رزرو، یک لینک یک‌بارمصرف ۱۵ دقیقه‌ای پیامک می‌شود و اطلاعات با **AES-256-GCM** رمزنگاری می‌شوند و همیشه ماسک (`******1234`) نمایش داده می‌شوند.
- **ضدتداخل واقعی** — رزرو هم‌زمان یک اسلات فقط برای یکی موفق است، با **PostgreSQL Exclusion Constraint** (`btree_gist`) نه با تایمر یا قفل اپلیکیشن.
- **تقویم شمسی بومی** — تبدیل دقیق جلالی با ICU4X، هفته از شنبه، ارقام فارسی (Vazirmatn FD) و فونت مونو برای ساعت/موبایل/کد ملی.
- **API-first و آماده مقیاس** — API کاملاً stateless، صف کارها روی خود PostgreSQL (`SKIP LOCKED`)، بدون Redis، آماده برای ده‌ها/صدها Tenant روی یک سرور.

### مقیاس و اهدافی که برایش مهندسی شده

| محور | هدف | وضعیت |
|---|---|---|
| چندمستأجری روی یک دیتابیس | Pool مشترک + `tenant_id` + RLS روی همه جداول دامنه | ✅ پیاده و تست‌شده |
| مقیاس پایلوت | ۱۰۰ Tenant فعال روی یک VPS `2vCPU / 4GB / 40GB NVMe` بدون تغییر معماری | هدف NFR-05 (تست بار در فاز M4) |
| کارایی API | p95 پاسخ REST زیر `150ms` روی ۵۰ RPS و مصرف `RSS < 100MB` در idle | هدف NFR-01 (بنچمارک M2 با k6/oha) |
| نرخ تبدیل تماس به اقدام ثبت‌شده | ≥ ۴۰٪ | هدف KPI پایلوت (PRD §۷) |
| رزرو دوباره / تداخلی | **صفر** — تضمین در لایه دیتابیس | ✅ با `no_overlap` و تست هم‌زمانی |
| رخداد نشت داده بین Tenant | **صفر** | ✅ تست `tests/isolation.rs` در هر اجرا |
| نرخ تکمیل فرم هویت از لینک پیامکی | ≥ ۶۰٪ | هدف KPI پایلوت |

> اعداد بالا «هدف‌های» مستندات محصول‌اند (مثل `NFR-01` و `NFR-05`) و ادعای اندازه‌گیری‌شده نیستند؛ نتایج واقعی پس از بنچمارک M2 و پایلوت M3 اندازه‌گیری و گزارش می‌شوند.

---

## تصاویر برنامه (UI واقعی، Dioxus 0.7 + Aurora)

### دسکتاپ

| داشبورد — KPI، نوبت‌های امروز، تماس‌های اخیر زنده | کانبان سرنخ‌ها |
|---|---|
| ![داشبورد](docs/screenshots/dashboard.png) | ![سرنخ‌ها](docs/screenshots/leads.png) |

| جزئیات سرنخ (دراور) — تایم‌لاین، یادداشت، انتقال مرحله | تقویم شمسی — گرید ماه + پنل روز |
|---|---|
| ![جزئیات سرنخ](docs/screenshots/lead-drawer.png) | ![تقویم](docs/screenshots/calendar.png) |

| Command Palette (`Ctrl+K`) — جستجوی صفحات و سرنخ‌ها | تنظیمات — اطلاعات کسب‌وکار |
|---|---|
| ![Command Palette](docs/screenshots/command-palette.png) | ![تنظیمات](docs/screenshots/settings-general.png) |

| تنظیمات — منابع و خدمات قابل ارائه | تنظیمات — ساعات کاری هفتگی (با بازه ناهار) |
|---|---|
| ![منابع](docs/screenshots/settings-resources.png) | ![ساعات کاری](docs/screenshots/settings-hours.png) |

| فرم عمومی تکمیل هویت (لینک پیامکی) | تأیید نهایی نوبت |
|---|---|
| ![فرم هویت](docs/screenshots/identity-form.png) | ![تأیید](docs/screenshots/identity-success.png) |

| داشبورد Tenant دوم (املاک — تم بنفش) |  |
|---|---|
| ![املاک](docs/screenshots/dashboard-real-estate.png) | هر Tenant رنگ برند، کاربران، خدمات و داده مستقل خود را دارد. |

### موبایل و تبلت (Responsive)

| موبایل — داشبورد | موبایل — سرنخ‌ها | موبایل — تقویم | موبایل — تنظیمات |
|---|---|---|---|
| ![موبایل داشبورد](docs/screenshots/m-dashboard.png) | ![موبایل سرنخ‌ها](docs/screenshots/m-leads.png) | ![موبایل تقویم](docs/screenshots/m-calendar.png) | ![موبایل تنظیمات](docs/screenshots/m-settings.png) |

| موبایل — رزرو نوبت | موبایل — فرم هویت | تبلت — داشبورد |
|---|---|---|
| ![رزرو موبایل](docs/screenshots/mobile-booking.png) | ![هویت موبایل](docs/screenshots/mobile-identity.png) | ![تبلت](docs/screenshots/tablet-dashboard.png) |

جزئیات پاسخگویی در بخش [پاسخگویی](#پاسخگویی-responsive) آمده است.

---

## معماری در یک نگاه

```mermaid
flowchart LR
  C[مشتری تماس‌گیرنده] -->|تماس تلفنی| VA[دستیار صوتی Null]
  VA -->|REST + API Key + HMAC| API[Null CRM API — Rust/axum]
  STAFF[پذیرش / مدیر / مالک] -->|Dioxus 0.7 Web UI| API
  API --> PG[(PostgreSQL 16 + RLS + FORCE)]
  API -->|صف SMS| SMS[آداپتور پیامک — console در دمو]
  SMS -->|لینک یک‌بارمصرف ۱۵ دقیقه| C
  C -->|فرم عمومی هویت| API
  API -->|SSE زنده| STAFF
  API -->|Webhook + HMAC| EXT[سامانه‌های ثالث — فاز ۲]
```

- **Modular Monolith** در Rust: axum 0.8 + tokio + SQLx 0.8 + PostgreSQL 16
- **قرارداد اول**: `openapi-spec.yaml` مرجع سرور و UI؛ همه خطاها `application/problem+json` با `type, title, status, detail, code, trace_id`
- **ایزولاسیون چندمستأجری**: هر تراکنش دامنه `BEGIN → set_config('app.tenant_id', <uuid>, true) → کوئری‌ها → COMMIT`؛ `tenant_id` فقط از JWT (`tid`) یا API Key استخراج می‌شود و هدر `X-Tenant-ID` نادیده گرفته می‌شود
- **رویدادهای زنده**: `tokio::broadcast` به‌ازای هر Tenant و پخش با SSE (`call.created`, `lead.created`, `lead.stage_changed`, `appointment.created`, `appointment.confirmed`, `appointment.cancelled`) بدون PII در payload
- **کارهای پس‌زمینه** (Postgres `SKIP LOCKED`، بدون Redis): ارسال وب‌هوک با ۵ تلاش و backoff`10s, 1m, 10m, 1h, 6h`، یادآور پیامکی ۲۴ ساعته، پاکسازی توکن‌ها

---

## نقشه کامل نیازمندی‌ها (PRD → کد)

| شناسه | قابلیت | وضعیت پیاده‌سازی |
|---|---|---|
| FR-01 | ورود با موبایل+رمز، JWT ۱۵ دقیقه، Refresh چرخشی ۳۰ روزه، قفل ۵ خطا / ۱۵ دقیقه، تشخیص استفاده مجدد | ✅ |
| FR-02 | چندمستأجری با RLS + FORCE + نقش اپلیکیشن NOBYPASSRLS + تست دو Tenant | ✅ |
| FR-03 | نقش‌های `owner, manager, staff, viewer` و ماتریس دسترسی PRD §۵ | ✅ |
| FR-04 | CRUD سرنخ، جستجوی فارسی روی نام/موبایل (حتی ارقام فارسی)، فیلتر، صفحه‌بندی cursor، هشدار تکراری (`409 duplicate_phone` + `existing_lead_id`) | ✅ |
| FR-05 | کانبان ۵مرحله‌ای با Drag & Drop + جابه‌جایی کیبورد (`Ctrl+←/→`) + تایم‌لاین و Audit | ✅ |
| FR-06 | خدمات (۱۵/۲۰/۳۰/۴۵/۶۰ دقیقه + بافر)، منابع (شخص/اتاق)، ساعات کاری هفتگی (شنبه=۰ … جمعه=۶) | ✅ |
| FR-07 | `GET /availability` با میلادی یا `jalali_date`، حذف اسلات‌های رزروشده و بافر و بازه ناهار و جمعه، auto-assign اولین منبع آزاد | ✅ |
| FR-08 | رزرو، تغییر زمان/منبع با `version`، لغو، وضعیت‌ها؛ Exclusion Constraint؛ Idempotency-Key با TTL ۲۴ ساعت | ✅ |
| FR-09 | لینک پیامکی یک‌بارمصرف ۱۵ دقیقه‌ای، فرم عمومی، اعتبارسنجی checksum ایران، رمزنگاری AES-256-GCM، ماسک کردن، قفل ۳ تلاش | ✅ |
| FR-10 | `POST /calls` با API Key + HMAC-SHA256 (±۳۰۰ ثانیه)، پیامدهای `booked, lead_created, transferred, faq, missed, other`، شبیه‌ساز `demo-sim` | ✅ |
| FR-11 | رویدادهای زنده SSE برای همان Tenant + به‌روزرسانی زنده UI | ✅ |
| FR-12 | داشبورد با SQL واقعی: تماس‌ها، بی‌پاسخ، نوبت ساخته/تأییدشده، سرنخ جدید، نرخ تبدیل، no-show، top intents | ✅ |
| FR-13 | ممیزی append-only (نقش اپلیکیشن مجوز UPDATE/DELETE ندارد) — قابل مشاهده برای owner/manager | ✅ |
| FR-14 | وب‌هوک خروجی با secret یک‌بارمصرف و امضای HMAC + ۵ تلاش با backoff | ✅ |
| FR-15 | یادآور پیامکی ۲۴ ساعت قبل از نوبت تأییدشده (قابل تنظیم per-tenant ۱ تا ۷۲ ساعت) | ✅ |

---

## استک فنی

| لایه | انتخاب |
|---|---|
| زبان و وب‌فریم‌ورک | Rust 1.87+ · axum 0.8 · tokio |
| دیتابیس | PostgreSQL 16 · SQLx 0.8 · `btree_gist` · RLS با FORCE |
| UI | Dioxus 0.7 (Web) · CSS اختصاصی Aurora · فونت Vazirmatn FD + JetBrains Mono (لوکال) |
| تقویم | ICU4X (`icu_calendar`) — تبدیل جلالی ↔ میلادی |
| احراز هویت | JWT HS256 (۱۵ دقیقه) + Refresh چرخشی (hash در DB، کوکی httpOnly) |
| رمزنگاری | Argon2id (`m=64MiB, t=3, p=1`) · AES-256-GCM برای فیلدهای هویتی · HMAC-SHA256 برای سرویس و وب‌هوک |
| شناسه‌ها | UUIDv7 |
| لاگ | `tracing` + `tracing-subscriber` (JSON با `trace_id`) |
| استقرار | Dockerfile · docker-compose (Postgres + server + Caddy) · CI با GitHub Actions |

---

## شروع سریع (اجرای لوکال)

پیش‌نیازها: Rust 1.87+، PostgreSQL 16، و برای build UI: `dx` نسخه 0.7.10 (`dioxus-cli`) و target `wasm32-unknown-unknown`.

```powershell
# 1) تنظیمات
Copy-Item .env.example .env      # DATABASE_URL / DATABASE_ADMIN_URL / JWT_SECRET / FIELD_ENCRYPTION_KEY را ویرایش کنید

# 2) ساخت دیتابیس (در صورت نبود)، اعمال migration و داده دمو (دو Tenant)
cargo run -p null-crm-server --bin admin -- seed-demo

# 3) اجرای API
cargo run -p null-crm-server --bin null-crm-server
#   GET http://localhost:8080/healthz -> ok
#   GET http://localhost:8080/readyz  -> ready

# 4) Build رابط کاربری
.\scripts\build-ui.ps1 -ApiBase "http://localhost:8080/api/v1"
# خروجی تمیز در crates/ui/dist ساخته می‌شود.
# روش الف) سرو استاتیک:
node scripts/serve-ui.mjs "crates/ui/dist" 5173
# روش ب) سرو از همان سرور API (تک‌باینری): UI_DIST_DIR=crates/ui/dist را در .env بگذارید.
```

> نکته: آدرس API در زمان build داخل wasm قرار می‌گیرد (`NULL_CRM_API_BASE`)؛ اگر آن را عوض کردید، UI را دوباره build کنید.

### حساب‌های دمو (`admin seed-demo`)

رمز همه کاربران: `Demo@12345`

| کسب‌وکار | slug | کاربران |
|---|---|---|
| کلینیک لبخند (clinic) | `clinic-demo` | مالک `09120000001` · مدیر `09120000002` · کارمند `09120000003` · بازدیدکننده `09120000004` |
| املاک آفتاب (real_estate) | `real-estate-demo` | مالک `09120000011` · مدیر `09120000012` |

`seed-demo` برای هر Tenant یک API Key دستیار صوتی صادر می‌کند و فقط یک‌بار چاپ می‌کند.

---

## شبیه‌ساز دستیار صوتی (`demo-sim`)

```powershell
demo-sim --api http://localhost:8080 --api-key "<API_KEY>" --scenario all
demo-sim --api http://localhost:8080 --api-key "<API_KEY>" --scenario booked `
    --owner-phone 09120000001 --owner-password Demo@12345
```

سناریوها: `faq` · `lead` · `transferred` · `missed` · `booked` · `all`.
در سناریوی `booked` نوبت با دستیار صوتی ثبت می‌شود و لینک یک‌بارمصرف تکمیل هویت از `/api/v1/dev/sms-outbox` خوانده و چاپ می‌شود.

### امضای درخواست دستیار صوتی
هدرهای اجباری: `X-Api-Key` · `X-Null-Timestamp` (ثانیه Unix، پنجره ±۳۰۰ ثانیه) · `X-Null-Signature`

```text
canonical        = METHOD + "\n" + PATH + "\n" + X-Null-Timestamp + "\n" + hex(sha256(body))
X-Null-Signature = hex(HMAC-SHA256(api_key, canonical))
```

- `PATH` همان مسیر درخواست است، مثل `/api/v1/calls`
- کلید API خام به‌عنوان کلید HMAC استفاده می‌شود (در دیتابیس فقط هش SHA-256 و نسخه رمزنگاری‌شده نگهداری می‌شود)
- همه خطاهای احراز سرویس `401` با `code=signature_invalid` و پیام یکسان هستند تا جزئیات فاش نشود

---

## API

همه مسیرهای [`openapi-spec.yaml`](openapi-spec.yaml) پیاده‌سازی شده‌اند:

**Auth** · `POST /auth/login` · `POST /auth/refresh` · `POST /auth/logout` · `GET /me`
**Tenant** · `GET /tenant` · `PATCH /tenant`
**Users** · `GET /users` · `POST /users` · `PATCH /users/{id}/role`
**Leads** · `GET/POST /leads` · `GET/PATCH /leads/{id}` · `POST /leads/{id}/stage` · `POST /leads/{id}/notes` · `GET /leads/{id}/timeline`
**Catalog** · `GET/POST /services` · `PATCH/DELETE /services/{id}` · `GET/POST /resources` · `PATCH /resources/{id}` · `PUT /resources/{id}/hours`
**Appointments** · `GET /availability` · `GET/POST /appointments` · `GET/PATCH /appointments/{id}` · `POST /appointments/{id}/cancel` · `POST /appointments/{id}/status` · `POST /appointments/{id}/identity-link`
**Public** · `GET/POST /public/identity/{token}`
**Calls** · `POST /calls` (سرویس) · `GET /calls` · `GET /calls/{id}`
**Events** · `GET /events` (SSE)
**Insights** · `GET /stats/overview?range=today|7d|30d` · `GET /audit`
**Webhooks** · `GET/POST /webhooks` · `DELETE /webhooks/{id}`
**Health** · `GET /healthz` · `GET /readyz`

دو مسیر اضافه (خارج از قرارداد OpenAPI، برای UI و دمو):

- `GET /api/v1/resources/{id}/hours` — خواندن ساعات کاری منبع در فرم تنظیمات
- `GET /api/v1/dev/sms-outbox` — فقط در `APP_ENV=development`؛ ۲۰ پیامک آخر (از جمله لینک تکمیل هویت)

---

## امنیت و چمدستمستأجری

- **استخراج Tenant فقط از credential**: JWT claim `tid` یا API Key؛ هدر `X-Tenant-ID` هرگز منبع نیست
- **RLS با FORCE** روی ۱۷ جدول دامنه + نقش `null_crm_app` با `NOSUPERUSER` و `NOBYPASSRLS`
- **ممیزی append-only**: `REVOKE UPDATE, DELETE, TRUNCATE ON audit_log FROM null_crm_app`
- **رمزنگاری فیلدهای هویتی** با AES-256-GCM؛ فقط `owner` نام خانوادگی بازگشایی‌شده را می‌بیند؛ کد ملی همیشه ماسک است
- **سیاست رمز عبور**: Argon2id، قفل ۱۵ دقیقه‌ای پس از ۵ ورود ناموفق، Rate limit ورود ۱۰/دقیقه/IP و فرم عمومی ۵/دقیقه/IP
- **ضدتداخل رزرو** با Exclusion Constraint در PostgreSQL
- **وب‌هوک خروجی** با امضای HMAC و هدرهای `X-Null-Timestamp`، `X-Null-Signature`، `X-Null-Event`، `X-Null-Delivery`
- **بدون PII در لاگ**: شماره تماس در لاگ‌ها ماسک می‌شود و query string لاگ نمی‌شود

---

## تست‌ها و کیفیت

```powershell
# با PostgreSQL 16 در دسترس (پیش‌فرض: postgres://postgres@127.0.0.1:55432/postgres)
.\scripts\test.ps1
# یا با آدرس دلخواه:
.\scripts\test.ps1 -DatabaseAdminUrl "postgres://postgres:postgres@127.0.0.1:5432/postgres"
```

**۸۳ تست، همه موفق** — هر تست یک دیتابیس موقت روی PostgreSQL واقعی می‌سازد، migrationها را اجرا می‌کند، روتور واقعی axum را می‌سازد و در پایان دیتابیس را حذف می‌کند:

| دسته | تعداد | نمونه پوشش |
|---|---|---|
| `crates/shared` (واحد) | ۱۲ | تبدیل جلالی، کد ملی، cursor، اعتبارسنجی موبایل |
| `crates/server` (واحد) | ۱۴ | AES-256-GCM، HMAC (بردار تست RFC 4231)، JWT، Argon2، Rate limit، بافر و اسلات |
| `crates/ui` (واحد) | ۳ | قالب اعداد/تاریخ فارسی، ارقام فارسی، زمان نسبی |
| `tests/auth.rs` | ۱۱ | ورود، قفل ۵ خطا/۱۵ دقیقه، چرخش Refresh، تشخیص استفاده مجدد، خروج، ماتریس نقش‌ها، آخرین مالک |
| `tests/leads.rs` | ۸ | CRUD، تکراری، جستجوی فارسی/ارقام فارسی، فیلتر، صفحه‌بندی cursor، تایم‌لاین، تمدید تکراری، Idempotency |
| `tests/catalog_availability.rs` | ۴ | CRUD خدمات/منابع، اعتبارسنجی ساعات، حذف بازه ناهار و جمعه، حذف اسلات‌های رزروشده |
| `tests/appointments.rs` | ۹ | رزرو، auto-assign، **رقابت هم‌زمان دو درخواست روی یک اسلات**، Idempotency، `version_conflict`، لغو/وضعیت |
| `tests/identity.rs` | ۷ | فرم عمومی، انقضا (410)، یک‌بارمصرفی، قفل ۳ تلاش، ماسک و رمزنگاری، Rate limit، مسیر dev |
| `tests/calls_events.rs` | ۹ | امضای HMAC و پنجره زمانی، Idempotency تماس، آمار با SQL واقعی، ممیزی، تحویل و retry وب‌هوک، **ایزولاسیون SSE** |
| `tests/isolation.rs` | ۳ | دو Tenant روی همه endpointها (همه ۴۰۴)، نادیده‌گرفتن `X-Tenant-ID`، اثبات RLS در سطح دیتابیس |
| `tests/jobs.rs` | ۳ | یادآور پیامکی ۲۴ ساعته (و تنظیم ۱۲ ساعته)، پاکسازی، وب‌هوک غیرفعال |

گیت‌های دیگر:

- `cargo fmt --all -- --check` ✅
- `cargo clippy -p null-crm-shared -p null-crm-server -p null-crm-ui --all-targets -- -D warnings` ✅
- `dx build --web` (Dioxus 0.7.10) ✅ بدون هشدار
- تست مرورگر واقعی (Chrome) در `1280×720`، `768×1024` و `390×844` ✅ با کنسول تمیز و صفر سرریز افقی

---

## طراحی UI: Aurora، آیکون‌های اختصاصی و حرکت

- **سیستم طراحی Aurora**: dark-first · glassmorphism · گرادیان‌های Aurora · RTL کامل · فونت Vazirmatn FD (ارقام فارسی) + JetBrains Mono
- **۳۸ آیکون اختصاصی «Null Aurora»** در `crates/ui/src/icons.rs` — بوم ۲۴×۲۴، استروک ۱٫۷۵ گرد، گوشه‌های ۳/۲/۱px، لایه دو-تون و «نقطه Null» به‌عنوان امضا؛ بدون کتابخانه آیکون خارجی
- **توکن‌های حرکت**: `--motion-fast: 150ms`، `--motion-base: 200ms`، `--motion-medium: 250ms`، `--motion-slow: 300ms`، `--ease-out: cubic-bezier(0.2, 0, 0, 1)`، `--ease-out-expo: cubic-bezier(0.05, 0.7, 0.1, 1)`
- **انیمیشن‌ها**: ورود صفحه (fade + slide)، ورود پله‌ای کارت‌های KPI (stagger ۴۰ms) + شمارش عددی، Toast با ورود/خروج و ماندگاری ۴۰۰۰ms، Scale-in مودال، Slide-in دراور، Drop-flash کارت‌های کانبان، Pulse نشانگر زنده، Press feedback — همه با احترام به `prefers-reduced-motion`
- **دسترس‌پذیری**: Command Palette به‌صورت combobox/listbox (`↑/↓`، `Enter`، `Esc`، `aria-activedescendant`)، بستن مودال و دراور با `Esc`، فوکوس اولیه در دیالوگ، `aria-live` برای Toastها و اعلام انتقال سرنخ در کانبان، `aria-current="page"` و عنوان صفحه پویا
- **متن‌نویسی UX**: پیام‌ها «چه چیزی + چه اتفاقی» را می‌گویند؛ حالت‌های خالی همیشه یک اقدام اصلی دارند؛ خطاها راه‌حل می‌دهند
- **گزارش تحقیق UI** با منابع رسمی (W3C APG، سورس Sonner، توکن‌های Motion در Material 3، Lucide Design Language، Phosphor، cmdk): [`docs/ui-research.md`](docs/ui-research.md)

### پاسخگویی (Responsive)

| محدوده | رفتار |
|---|---|
| دسکتاپ (بیش از ۹۰۰px) | سایدبار ثابت راست، KPI چهارستونه، کانبان ۵ستونه کامل |
| تبلت (۷۶۱ تا ۹۰۰px) | سایدبار به هدر افقی جمع‌شونده، KPI دوستونه، جدول‌ها تک‌ستونه |
| موبایل (۷۶۰px و کمتر) | ناوبری پایین ثابت (bottom nav)، تاپ‌بار فشرده، KPI تک‌ستونه، کانبان با اسکرول افقی و snap، فرم‌ها و مودال تمام‌عرض |

اندازه‌گیری‌شده با Chrome در سه viewport: `1280×720`، `768×1024` و `390×844`؛ در هر سه حالت `document.documentElement.scrollWidth == window.innerWidth`.

---

## دستورهای مدیریتی (`admin`)

```powershell
admin migrate
admin create-tenant --name "کلینیک نمونه" --slug clinic-x --vertical clinic `
    --owner-name "نام مالک" --owner-phone 09120000001 --owner-password "Demo@12345" --api-key-name voice_agent
admin create-user --tenant clinic-x --name "کارمند" --phone 09120000003 --password "Demo@12345" --role staff
admin issue-api-key --tenant clinic-x --name voice_agent
admin seed-demo
admin drop-test-databases
admin drop-database --name null_crm
```

## استقرار با داکر

```powershell
# ۱) ساخت UI و قرار دادن خروجی در crates/ui/dist
.\scripts\build-ui.ps1 -ApiBase "http://localhost:8080/api/v1" -Release
# ۲) اجرای کامل استک
docker compose up --build
# ۳) ساخت داده دمو در کانتینر
docker compose run --rm --entrypoint admin server seed-demo
```

سرویس‌ها: `postgres` (اسکریپت `docker/postgres-init.sh` نقش `null_crm_app` را می‌سازد)، `server` (پورت ۸۰۸۰) و `caddy` (پورت ۸۰؛ برای TLS واقعی دامنه را در `Caddyfile` بگذارید و `COOKIE_SECURE=true` کنید).

---

## ساختار مخزن

```text
.
├─ crates/
│  ├─ shared/              # DTOها، تقویم جلالی، کد ملی، cursor، helperها
│  ├─ server/              # axum API، migrationها، admin، demo-sim، تست‌های یکپارچه و isolation
│  └─ ui/                  # Dioxus 0.7: صفحات، کامپوننت‌ها، آیکون‌های اختصاصی، CSS Aurora، فونت‌ها
├─ docs/
│  ├─ ui-research.md       # گزارش تحقیق UI و منابع
│  └─ screenshots/         # تصاویر دسکتاپ، تبلت و موبایل
├─ docker/postgres-init.sh · Dockerfile · docker-compose.yml · Caddyfile
├─ scripts/                # build-ui.ps1 · test.ps1 · serve-ui.mjs
├─ .github/                # pull_request_template.md
├─ ci/github-actions.yml  # تعریف پایپ‌لاین CI (برای فعال‌سازی به .github/workflows/ci.yml کپی شود)
└─ مستندات محصول و معماری: prd.md · use-case.md · architecture.md · openapi-spec.yaml · design-guideline.md · pr-strategy.md · roadmap.md
```

## فهرست مستندات

| فایل | محتوا |
|---|---|
| [`prd.md`](prd.md) | نیازمندی‌های محصول، FR/NFR، نقش‌ها، معیارهای پذیرش |
| [`use-case.md`](use-case.md) | ۱۴ سناریوی کاربری کامل با جریان اصلی/فرعی |
| [`architecture.md`](architecture.md) | معماری، مدل داده، RLS، احراز هویت، توالی‌ها، استقرار |
| [`openapi-spec.yaml`](openapi-spec.yaml) | قرارداد API (OpenAPI 3.1) — مرجع پیاده‌سازی |
| [`design-guideline.md`](design-guideline.md) | سیستم طراحی «Aurora»، توکن‌ها، کامپوننت‌ها |
| [`docs/ui-research.md`](docs/ui-research.md) | گزارش تحقیق UI، منابع و تصمیم‌های پیاده‌سازی |
| [`pr-strategy.md`](pr-strategy.md) | جریان Git/PR، چک‌لیست ریویو، گیت‌های CI |
| [`roadmap.md`](roadmap.md) | نقشه راه هفته‌به‌هفته و سناریوی دموی جلسه |

---

## محدودیت‌های شناخته‌شده

- UI در این تحویل برای پلتفرم `web` (Dioxus 0.7) ساخته و تست شده است؛ نسخه Desktop (WebView) در همین کدبیس ممکن است ولی در این محیط build/تست نشده است.
- آداپتور پیامک در حالت دمو «console/outbox» است؛ اتصال به سرویس واقعی پیامک (سندباکس همراه اول) در فاز پایلوت انجام می‌شود.
- اجرای واقعی Docker daemon در محیط توسعه در دسترس نبود؛ `docker compose config` معتبر است ولی ایمیج در این محیط build نشده است.
- اعداد کارایی و مقیاس (p95، RSS، ۱۰۰ Tenant) اهداف مستندشده هستند و در فازهای M2/M4 اندازه‌گیری و گزارش می‌شوند.

---

## قانون طلایی

> Tenant فقط از credential (JWT / API Key) استخراج می‌شود؛ هرگز از هدر یا بدنه درخواست.
