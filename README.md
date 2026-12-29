# Null CRM — بسته مستندات فنی و محصول
مینی CRM چندمستاجره (Multi-Tenant) با Rust — محصول Null Team برای ارائه به مرکز تحقیق و نوآوری همراه اول.

> جایگزین فایل خالی «New Text Document.txt» در ساختار اولیه.

## این بسته چیست؟
مستندات کاملِ قابل‌پیاده‌سازی برای ساخت CRM سبک و رایگانی که همراه دستیار صوتی Null Team عرضه می‌شود:
تماس ورودی → سرنخ / نوبت / فرصت فروش → تأیید پیامکی (بدون خروج داده هویتی به مدل صوتی).

## فهرست فایل‌ها (به ترتیب خواندن)
| فایل | محتوا |
|---|---|
| prd.md | نیازمندی‌های محصول، FR/NFR، نقش‌ها، معیارهای پذیرش |
| use-case.md | ۱۴ سناریوی کاربری کامل با جریان اصلی/فرعی |
| architecture.md | معماری، مدل داده، RLS، احراز هویت، توالی‌ها، استقرار |
| openapi-spec.yaml | قرارداد API (OpenAPI 3.1) — مرجع پیاده‌سازی |
| design-guideline.md | سیستم طراحی «Aurora»، توکن‌ها، کامپوننت‌ها، انتخاب کتابخانه UI |
| pr-strategy.md | جریان Git/PR، چک‌لیست 리뷰، گیت‌های CI |
| roadmap.md | نقشه راه هفته‌به‌هفته + سناریوی دموی جلسه |

## استک خلاصه
- Backend: Rust · axum 0.8 · tokio · SQLx 0.8 · PostgreSQL 16 (RLS)
- UI: Dioxus 0.7 (Desktop برای دمو + Web برای پایلوت) · Tailwind CSS · فونت Vazirmatn/FD
- قرارداد: OpenAPI-first؛ همه زمان‌ها UTC، نمایش جلالی در UI

## قانون طلایی
Tenant فقط از credential (JWT / API Key) استخراج می‌شود؛ هرگز از هدر یا بدنه درخواست.

---

# پیاده‌سازی Null CRM v0.1.0

کد کامل در همین مخزن قرار دارد:

| مسیر | محتوا |
|---|---|
| `crates/shared` | DTOهای API مطابق `openapi-spec.yaml`، تبدیل تقویم جلالی با ICU4X، اعتبارسنجی کد ملی ایران، cursor و helperهای مشترک |
| `crates/server` | API با axum 0.8 + SQLx 0.8 + PostgreSQL 16؛ migrationها در `crates/server/migrations`؛ باینری‌های `null-crm-server`، `admin` و `demo-sim` |
| `crates/ui` | رابط کاربری وب با Dioxus 0.7 + طراحی «Aurora» (RTL، Vazirmatn FD، JetBrains Mono، حالت dark-first شیشه‌ای) |
| `docker/`، `Dockerfile`، `docker-compose.yml`، `Caddyfile` | استقرار: Caddy → server:8080 → postgres:16 |
| `ci/github-actions.yml` | تعریف گیت‌های CI: fmt، clippy، تست‌ها (شامل isolation)، تست و build UI، build داکر — برای فعال‌سازی در GitHub به `.github/workflows/ci.yml` کپی شود |
| `docs/ui-research.md` | گزارش تحقیق UI (منابع رسمی، یافته‌ها و تصمیم‌های پیاده‌سازی‌شده) |
| `scripts/test.ps1`، `scripts/build-ui.ps1`، `scripts/serve-ui.mjs` | اجرای تست‌ها، build پاک UI (با `index.html` تمیز و کپی به `crates/ui/dist`) و سرو استاتیک |

## تصاویر (UI واقعی، Dioxus 0.7 + Aurora)

| داشبورد | کانبان سرنخ‌ها |
|---|---|
| ![داشبورد](docs/screenshots/dashboard.png) | ![سرنخ‌ها](docs/screenshots/leads.png) |

| تقویم شمسی | تنظیمات |
|---|---|
| ![تقویم](docs/screenshots/calendar.png) | ![تنظیمات](docs/screenshots/settings-general.png) |

| جزئیات سرنخ (دراور) | منابع (تنظیمات) |
|---|---|
| ![جزئیات سرنخ](docs/screenshots/lead-drawer.png) | ![منابع](docs/screenshots/settings-resources.png) |

| فرم هویت (لینک پیامکی) | تأیید نهایی |
|---|---|
| ![فرم هویت](docs/screenshots/identity-form.png) | ![تأیید](docs/screenshots/identity-success.png) |

| ساعات کاری | داشبورد Tenant دوم (تم بنفش املاک) |
|---|---|
| ![ساعات کاری](docs/screenshots/settings-hours.png) | ![املاک](docs/screenshots/dashboard-real-estate.png) |

## آیکون‌های اختصاصی «Null Aurora»، حرکت و تجربه کاربری

- **مجموعه آیکون اختصاصی**: ۳۸ آیکون SVG دست‌ساز در `crates/ui/src/icons.rs` با زبان طراحی واحد: بوم ۲۴×۲۴ با حاشیه امن ۲px، استروک ۱٫۷۵ با سرها و اتصال‌های گرد، شعاع گوشه‌های ۳/۲/۱px، حداکثر ~۵ المان در هر آیکون، لایه دو-تون (`fill-opacity` حدود ۸–۱۲٪) و «نقطه Null» به‌عنوان امضای مجموعه. هیچ کتابخانه آیکون خارجی استفاده نشده است.
- **توکن‌های حرکت** در `crates/ui/assets/aurora.css`: `--motion-fast: 150ms`، `--motion-base: 200ms`، `--motion-medium: 250ms`، `--motion-slow: 300ms`، `--ease-out: cubic-bezier(0.2, 0, 0, 1)` و `--ease-out-expo: cubic-bezier(0.05, 0.7, 0.1, 1)`.
- **انیمیشن‌ها**: ورود صفحه (fade + slide 8px)، ورود پله‌ای کارت‌های KPI (Stagger ۴۰ms) همراه شمارش عددی، ورود/خروج Toast (۴۰۰۰ms + ۲۰۰ms خروج)، Scale-in مودال، Slide-in دراور، Drop-flash روی کارت جابه‌جا‌شده کانبان، Pulse روی نشانگر زنده، و بازخورد Press (scale 0.97) روی دکمه‌ها/کارت‌ها. همه انیمیشن‌ها با `prefers-reduced-motion` غیرفعال می‌شوند.
- **دسترس‌پذیری**: Command Palette به‌صورت combobox/listbox با `↑/↓`، `Enter`، `Esc` و `aria-activedescendant`؛ بستن مودال و دراور با `Esc`؛ فوکوس اولیه داخل دیالوگ؛ `aria-live` برای Toastها و اعلام انتقال سرنخ‌ها در کانبان؛ برچسب‌های `aria-label` برای دکمه‌های آیکونی و کنترل‌های زمان.
- **متن‌ها**: پیام‌های Toast و خطاها «چه چیزی + چه کاری» را می‌گویند (مثل «سرنخ «زهرا موسوی» به «در تماس» منتقل شد»)، دکمه‌ها فعل + مفعول هستند و وضعیت خالی همیشه یک اقدام اصلی پیشنهاد می‌دهد (حالت خالی سرنخ‌ها با دکمه «ساخت اولین سرنخ»).
- منبع و دلیل هر تصمیم در `docs/ui-research.md` ثبت شده است.

## پاسخگویی (Responsive)

رابط کاربری برای سه محدوده نمایش طراحی و تست شده است:

| محدوده | رفتار |
|---|---|
| دسکتاپ (بیش از ۹۰۰px) | سایدبار ثابت راست، شبکه ۴ستونه KPI، کانبان ۵ستونه کامل |
| تبلت (۷۶۱ تا ۹۰۰px) | سایدبار به هدر افقی جمع‌شونده تبدیل می‌شود، KPI دوستونه، جدول‌ها تک‌ستونه |
| موبایل (۷۶۰px و کمتر) | ناوبری پایین ثابت (bottom nav)، تاپ‌بار فشرده (جستجو، نام کسب‌وکار، اعلان، خروج)، KPI تک‌ستونه، کانبان با اسکرول افقی و snap، تقویم و فرم‌ها تمام‌عرض؛ صفر سرریز افقی |

| موبایل — داشبورد | موبایل — سرنخ‌ها | موبایل — تقویم | موبایل — تنظیمات |
|---|---|---|---|
| ![موبایل داشبورد](docs/screenshots/m-dashboard.png) | ![موبایل سرنخ‌ها](docs/screenshots/m-leads.png) | ![موبایل تقویم](docs/screenshots/m-calendar.png) | ![موبایل تنظیمات](docs/screenshots/m-settings.png) |

| تبلت — داشبورد | موبایل — فرم هویت |
|---|---|
| ![تبلت](docs/screenshots/tablet-dashboard.png) | ![موبایل هویت](docs/screenshots/mobile-identity.png) |

اندازه‌گیری‌شده با Chrome در سه viewport: `1280×720`، `768×1024` و `390×844` (در هر سه حالت `document.documentElement.scrollWidth == window.innerWidth`).

## شروع سریع (اجرای لوکال)

پیش‌نیازها: Rust 1.87+، PostgreSQL 16، و برای build رابط کاربری: `dx` نسخه 0.7.10 (`dioxus-cli`) و target `wasm32-unknown-unknown`.

```powershell
# 1) تنظیمات
Copy-Item .env.example .env      # مقادیر DATABASE_URL / JWT_SECRET / FIELD_ENCRYPTION_KEY را ویرایش کنید

# 2) ساخت دیتابیس (در صورت نبود)، اعمال migration و داده دمو (دو Tenant)
cargo run -p null-crm-server --bin admin -- seed-demo

# 3) اجرای API
cargo run -p null-crm-server --bin null-crm-server
#   GET http://localhost:8080/healthz -> ok
#   GET http://localhost:8080/readyz  -> ready

# 4) Build رابط کاربری (در ترمینال جدا)
.\scripts\build-ui.ps1 -ApiBase "http://localhost:8080/api/v1"
# خروجی تمیز در crates/ui/dist ساخته می‌شود (index.html بدون اسکریپت‌های dev).
# یا با dx serve --web --port 5173 اجرا کنید، یا با Node سرو کنید:
node scripts/serve-ui.mjs "crates/ui/dist" 5173
```

روش تک‌باینری: پوشه build‌شده UI را در `UI_DIST_DIR` قرار دهید تا سرور همان API، UI را هم روی همان پورت (`BIND_ADDR`) سرو کند (SPA fallback به `index.html`). `scripts/build-ui.ps1` خروجی `dx build --web` را در `crates/ui/dist` می‌گذارد و `crates/ui/index.prod.html` را جایگزین `index.html` می‌کند.

> نکته: متغیر `NULL_CRM_API_BASE` در زمان کامپایل خوانده می‌شود (`option_env!`)؛ پس از تغییر آن، UI را دوباره build کنید.

## حساب‌های دمو (`admin seed-demo`)

رمز همه کاربران: `Demo@12345`

| کسب‌وکار (Tenant) | slug | نقش‌ها |
|---|---|---|
| کلینیک لبخند (clinic) | `clinic-demo` | مالک `09120000001` · مدیر `09120000002` · کارمند `09120000003` · بازدیدکننده `09120000004` |
| املاک آفتاب (real_estate) | `real-estate-demo` | مالک `09120000011` · مدیر `09120000012` |

`seed-demo` برای هر Tenant یک API Key دستیار صوتی هم صادر می‌کند و آن را فقط یک‌بار چاپ می‌کند (کلید خام در دیتابیس به‌صورت هش SHA-256 + نسخه رمزنگاری‌شده AES-256-GCM برای بررسی امضای HMAC نگهداری می‌شود).

## دستورهای مدیریتی (`admin`)

```powershell
admin migrate
admin create-tenant --name "کلینیک نمونه" --slug clinic-x --vertical clinic `
    --owner-name "نام مالک" --owner-phone 09120000001 --owner-password "Demo@12345" --api-key-name voice_agent
admin create-user --tenant clinic-x --name "کارمند" --phone 09120000003 --password "Demo@12345" --role staff
admin issue-api-key --tenant clinic-x --name voice_agent
admin seed-demo
admin drop-test-databases        # پاکسازی دیتابیس‌های موقت تست
admin drop-database --name null_crm   # حذف کامل یک دیتابیس (با احتیاط)
```

نقش‌ها: `owner`، `manager`، `staff`، `viewer`. ماتریس دسترسی مطابق `prd.md` بخش ۵ در سرور اعمال می‌شود.

## شبیه‌ساز دستیار صوتی (`demo-sim`)

```powershell
demo-sim --api http://localhost:8080 --api-key "<API_KEY چاپ‌شده توسط seed-demo>" --scenario all
demo-sim --api http://localhost:8080 --api-key "<API_KEY>" --scenario booked `
    --owner-phone 09120000001 --owner-password Demo@12345
```
سناریوها: `faq`، `lead`، `transferred`، `missed`، `booked`، `all`.
در سناریوی `booked` نوبت با دستیار صوتی ثبت می‌شود و لینک یک‌بارمصرف تکمیل هویت (SMS console) از `/dev/sms-outbox` خوانده و چاپ می‌شود.

### امضای درخواست سرویس (دستیار صوتی)
هدرهای اجباری: `X-Api-Key`، `X-Null-Timestamp` (ثانیه Unix، پنجره ±۳۰۰ ثانیه)، `X-Null-Signature`.

```text
canonical = METHOD + "\n" + PATH + "\n" + X-Null-Timestamp + "\n" + hex(sha256(body))
X-Null-Signature = hex(HMAC-SHA256(api_key, canonical))
```
- `PATH` همان مسیر درخواست است، مثل `/api/v1/calls`.
- کلید API خام به‌عنوان کلید HMAC استفاده می‌شود.
- همه خطاهای احراز سرویس با `401` و `code=signature_invalid` و پیام یکسان برگردانده می‌شوند.

## نقاط انتهایی API
همه مسیرهای `openapi-spec.yaml` پیاده‌سازی شده‌اند: احراز هویت (JWT ۱۵ دقیقه + Refresh چرخشی ۳۰ روزه در کوکی httpOnly)، کاربران، سرنخ‌ها + کانبان + تایم‌لاین، خدمات/منابع/ساعات کاری، availability، نوبت‌ها، فرم عمومی هویت با لینک پیامکی، تماس‌ها، SSE، آمار داشبورد، ممیزی و وب‌هوک‌ها.

دو مسیر اضافه (خارج از قرارداد OpenAPI، برای UI و دمو):
- `GET /api/v1/resources/{id}/hours` — خواندن ساعات کاری منبع برای فرم تنظیمات.
- `GET /api/v1/dev/sms-outbox` — فقط در `APP_ENV=development`؛ ۲۰ پیامک آخر (از جمله لینک تکمیل هویت) برای دمو بدون سرویس پیامک واقعی.

خطاها همیشه `application/problem+json` (RFC 7807) با فیلدهای `type,title,status,detail,code,trace_id` هستند.

## امنیت و چندمستاجری
- `tenant_id` فقط از JWT (`tid`) یا API Key استخراج می‌شود؛ هدر `X-Tenant-ID` نادیده گرفته می‌شود.
- هر تراکنش دامنه: `BEGIN → set_config('app.tenant_id', <uuid>, true) → کوئری‌ها → COMMIT`.
- نقش اپلیکیشن `null_crm_app` با `NOSUPERUSER` و `NOBYPASSRLS`؛ روی همه ۱۷ جدول دامنه `ENABLE` + `FORCE ROW LEVEL SECURITY`.
- `audit_log` فقط append-only است (نقش اپلیکیشن مجوز UPDATE/DELETE ندارد).
- کد ملی و نام خانوادگی با AES-256-GCM رمزنگاری و ذخیره می‌شوند؛ کد ملی در پاسخ‌ها همیشه ماسک (`******1234`) است و فقط مالک، نام خانوادگی بازگشایی‌شده را می‌بیند.
- Argon2id (m=64MiB, t=3, p=1)، قفل ۱۵ دقیقه‌ای پس از ۵ ورود ناموفق، rate-limit در حافظه (login ۱۰/دقیقه/IP، فرم هویت عمومی ۵/دقیقه/IP و ۳ تلاش/توکن).
- Exclusion Constraint پایگاه داده (`no_overlap` با `btree_gist`) تضمین می‌کند رزرو هم‌زمان یک اسلات فقط برای یکی موفق باشد → دیگری `409 slot_taken` با ۳ اسلات جایگزین.
- امضای وب‌هوک خروجی با همان طرح canonical و هدرهای `X-Null-Timestamp`، `X-Null-Signature`، `X-Null-Event`، `X-Null-Delivery` ارسال می‌شود.

## تست‌ها
```powershell
# با PostgreSQL 16 در دسترس (پیش‌فرض: postgres://postgres@127.0.0.1:55432/postgres)
.\scripts\test.ps1
# یا با آدرس دلخواه:
.\scripts\test.ps1 -DatabaseAdminUrl "postgres://postgres:postgres@127.0.0.1:5432/postgres"
```
هر تست یک دیتابیس موقت می‌سازد، migrationها را اجرا می‌کند، روتور واقعی axum را می‌سازد و در پایان دیتابیس را حذف می‌کند. پوشش:
- واحد: `crates/shared` (۱۲ تست: جلالی، کد ملی، cursor، گوشی)، `crates/server` (۱۴ تست: رمزنگاری، HMAC، JWT، رمز عبور، rate limit، اسلات/بافر)، `crates/ui` (۳ تست: فرمت اعداد و تاریخ فارسی).
- یکپارچه (PostgreSQL واقعی): ورود/قفل/چرخش Refresh و تشخیص استفاده مجدد، دسترسی‌ها (ماتریس نقش‌ها)، سرنخ‌ها و جستجوی فارسی و صفحه‌بندی، کاتالوگ و availability و تعطیلی جمعه/بازه ناهار، نوبت‌ها (هم‌زمانی، Idempotency، version، لغو/وضعیت)، لینک پیامکی و فرم هویت (انقضا، یک‌بارمصرف، قفل ۳ تلاش)، تماس‌ها و امضای HMAC، SSE و ایزولاسیون رویداد، آمار، ممیزی، وب‌هوک + retry، و `tests/isolation.rs` (دو Tenant روی همه endpoints + اثبات RLS در سطح دیتابیس).

## داکر
```powershell
# ساخت UI و قرار دادن خروجی در crates/ui/dist (برای سرو از طریق سرور)
.\scripts\build-ui.ps1 -ApiBase "http://localhost:8080/api/v1" -Release
docker compose up --build
```
سرویس‌ها: `postgres` (با اسکریپت `docker/postgres-init.sh` برای ساخت نقش `null_crm_app`)، `server` (پورت ۸۰۸۰) و `caddy` (پورت ۸۰؛ برای TLS واقعی دامنه را در `Caddyfile` بگذارید).
برای ساخت داده دمو در کانتینر: `docker compose run --rm --entrypoint admin server seed-demo`.

## محدودیت‌های شناخته‌شده
- UI در این تحویل برای پلتفرم `web` (Dioxus 0.7) ساخته و تست شده است؛ اجرای Desktop (WebView) در همین کدبیس امکان‌پذیر است ولی در این محیط build/تست نشده است.
- آداپتور پیامک در حالت دمو «console/outbox» است؛ اتصال به سرویس واقعی پیامک در فاز پایلوت انجام می‌شود.
- `dx` در این محیط نسخه 0.7.10 بود؛ `dx build --web --release` برای استقرار توصیه می‌شود.