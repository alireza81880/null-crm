# PR Strategy — Null CRM
هدف: توسعه انفرادیِ حرفه‌ای‌نما و قابل‌دفاع در جلسه — تاریخچه Git تمیز، گیت‌های کیفیت واقعی.

## ۱. مدل شاخه‌ها
- main همیشه سبز و قابل‌دمو (Trunk-based). شاخه‌های کوتاه‌عمر (< ۲ روز).
- نام‌گذاری: feat/leads-kanban · fix/slot-overlap · chore/ci-clippy · docs/openapi-availability
- شاخه فریز دمو: demo/mci از main در پایان هفته ۴ تگ می‌خورد؛ فقط fix بحرانی cherry-pick شود.

## ۲. کامیت‌ها (Conventional)
feat(leads): افزودن فیلتر منبع | fix(appointments): هندل 23P01 → 409 | test(isolation): سناریوی cross-tenant
refactor(ui): استخراج StatCard | docs(openapi): نمونه رزرو صوتی | chore(deps): ارتقای sqlx
هر کامیت یک تغییر منطقی؛ پیام فارسی یا انگلیسی، اما نوع/اسکوپ انگلیسی ثابت.

## ۳. قالب PR (در .github/pull_request_template.md)
```text
## چه چیزی و چرا
لینک FR/UC: FR-08 / UC-06
## تغییرات
- ...
## اسکرین‌شات/گیف (اگر UI)
## چک‌لیست
- [ ] تست ایزولاسیون دو Tenant پاس است (اجباری اگر repo/migration تغییر کرده)
- [ ] migration برگشت‌پذیر است یا دلیل برگشت‌ناپذیری نوشته شده
- [ ] هیچ PII (موبایل/کد ملی) در لاگ/تریس جدید نیست
- [ ] خطاها problem+json با code دامنه درست
- [ ] openapi-spec.yaml به‌روز شده (یا diff ندارد)
- [ ] اسکرین‌شات RTL + اعداد فارسی پیوست است (UI)
```

## ۴. گیت‌های CI (همه اجباری قبل merge)
| گیت | ابزار |
|---|---|
| فرمت | cargo fmt --check |
| لینت | cargo clippy --workspace -- -D warnings |
| تست | cargo test --workspace (شامل tests/isolation.rs با testcontainers) |
| SQL | sqlx migrate run + cargo sqlx prepare --check |
| امنیت وابستگی | cargo deny check + cargo audit |
| قرارداد | تولید utoipa و diff با openapi-spec.yaml |
| UI | dx build (web) موفق |

## ۵. قواعد بازبینی
- سقف راهنما: ≤ ۴۰۰ خط diff در هر PR (migrationهای بزرگ مستثنا با توضیح).
- CODEOWNERS: crates/server و migrations → علیرضا (بازبینی مضاعف با چک‌لیست، حتی برای خودت: بازخوانی diff پس از ۱ ساعت).
- تغییر RLS/policy/کلید رمزنگاری = برچسب security + اجرای دستی isolation suite + یادداشت در audit طراحی.
- Merge: Squash؛ عنوان = پیام conventional نهایی. حذف شاخه پس از merge.

## ۶. برچسب‌ها
type:feat/fix/chore/docs · area:api/ui/db/sms · risk:security · milestone:M1-demo/M2-benchmark/M3-pilot

## ۷. نردبان PRها (نقشه اجرایی — مطابق roadmap)
PR-01 workspace+CI · PR-02 docker+pg+migrations پایه · PR-03 auth+JWT · PR-04 tenancy+RLS+isolation tests
PR-05 users/roles · PR-06 پوسته UI+توکن‌های Aurora · PR-07 leads API · PR-08 کانبان
PR-09 catalog+hours · PR-10 availability+exclusion · PR-11 appointments API · PR-12 تقویم جلالی UI
PR-13 SMS magic-link · PR-14 calls ingest+demo-sim · PR-15 SSE · PR-16 stats+داشبورد
PR-17 audit+webhooks+reminders · PR-18 seed+پولیش دمو · PR-19 hardening (rate-limit/backups) · PR-20 onboarding پایلوت

## ۸. نسخه‌دهی و انتشار
SemVer: v0.1.0 = M1 دمو · v0.2.0 = بنچمارک MCI · v0.3.0 = پایلوت. تگ روی main + CHANGELOG از کامیت‌ها.
Definition of Done: کد + تست + مستندات به‌روز + دمو دستی روی seed + CI سبز.