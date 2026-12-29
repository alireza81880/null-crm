# Design Guideline — Null CRM «Aurora»
زبان طراحی: Dark-first · Glassmorphism · گرادیان‌های Aurora · RTL فارسی · حرکت نرم و هدفمند.
هدف: در ۳ ثانیه اول دمو، داور بگوید «این با بقیه فرق دارد».

## ۱. انتخاب کتابخانه UI راست (تصمیم نهایی: Dioxus 0.7)
| گزینه | رندر | فارسی/RTL | زیبایی سفارشی | بلوغ | حکم |
|---|---|---|---|---|---|
| Dioxus 0.7 | WebView (و رندرر نیتیو جدید) | عالی (موتور مرورگر) | عالی (CSS/Tailwind کامل) | پایدار، فول‌استک با axum | ✅ انتخاب |
| Iced | GPU نیتیو | shaping خوب، ولی RTL دستی | متوسط (theme محدودتر) | خوب | گزینه دوم |
| Slint | GPU نیتیو | خوب | خوب با DSL اختصاصی | خوب؛ لایسنس رایگان با شرط attribution | اگر DSL خواستی |
| egui | immediate-mode | ضعیف برای RTL/انیمیشن | محدود | عالی برای ابزار داخلی | فقط پنل ادمین |
| Makepad | تماماً GPU | ممکن ولی پرتلاش | خیره‌کننده (shader) | اکوسیستم کوچک‌تر | ریسک زمان دمو |
چرا Dioxus: یک کدبیس Rust → خروجی Desktop (دمو آفلاین مطمئن) + Web (فرم پیامکی و پایلوت)؛
RSX شبیه JSX ولی همه‌چیز Rust؛ Tailwind از asset pipeline خود CLI.
منابع: dioxuslabs.com (Release 0.7) · github.com/dioxuslabs/dioxus · slint.dev (License) · github.com/makepad/makepad

## ۲. توکن‌های رنگ (Dark = پیش‌فرض)
| توکن | مقدار | کاربرد |
|---|---|---|
| bg/base | #0B0F1A | پس‌زمینه اپ |
| bg/aurora-1 | radial #6366F1 @ 12% opacity | لکه نور بالا-راست |
| bg/aurora-2 | radial #22D3EE @ 10% | لکه نور پایین-چپ |
| surface/glass | rgba(255,255,255,0.04) + blur 16px | کارت‌ها/پنل‌ها |
| border/glass | rgba(255,255,255,0.08) | حاشیه ۱px |
| brand/primary | #5B8CFF | دکمه اصلی، لینک، فوکوس |
| brand/gradient | 135deg #5B8CFF → #22D3EE | CTA، لوگوتایپ، نمودار |
| accent/violet | #A78BFA | سرنخ‌ها |
| success | #34D399 | confirmed، موفق |
| warning | #FBBF24 | pending_identity |
| danger | #F87171 | لغو، ناموفق، خطا |
| text/primary | #F4F7FB | متن اصلی |
| text/secondary | #9AA7BD | توضیحات |
| text/muted | #64748B | placeholder |
Light (فاز ۲): base #F6F8FC، surface #FFFFFF، همان brandها با کنتراست تنظیم‌شده.

## ۳. تایپوگرافی
- قلم اصلی: Vazirmatn (وزن‌های 300–800). ارقام فارسی: Vazirmatn FD (نسخه Farsi-Digits).
- لاتین/کد/شناسه/موبایل: JetBrains Mono با dir=ltr روی همان span.
- مقیاس: display 32/800 (عدد KPI) · h1 24/700 · h2 18/600 · body 14/400 · caption 12/400 · line-height 1.7 فارسی.
- اعداد KPI با count-up انیمیشن ۶۰۰ms؛ تاریخ‌ها همیشه جلالی «۱۲ دی ۱۴۰۵».

## ۴. فاصله، گردی، سایه، حرکت
- Spacing پایه ۴px: 4/8/12/16/24/32/48. گاتر صفحات ۲۴.
- Radius: sm 8 · md 12 · lg 16 · xl 24 · pill full. کارت شیشه‌ای = lg.
- Shadow/glow: 0 0 24px rgba(91,140,255,.35) فقط برای CTA و حالت focus؛ کارت‌ها سایه نرم 0 8 32 rgba(0,0,0,.35).
- Motion: مدت 150–250ms؛ منحنی cubic-bezier(0.2, 0.8, 0.2, 1)؛ ورود صفحات fade + slide 8px؛
  prefers-reduced-motion → همه انیمیشن‌ها off (به‌جز ضروری).

## ۵. قواعد RTL
- ریشه dir=rtl؛ همه فاصله‌ها با خواص منطقی (margin-inline-start/end).
- آیکون‌های جهت‌دار (فلش بازگشت/جلو) آینه شوند؛ آیکون‌های خنثی نه.
- موبایل، کد ملی، شناسه، ساعت HH:MM داخل span با dir=ltr.
- Toast گوشه بالا-چپ (آینه LTR)؛ Drawer از راست.

## ۶. کامپوننت‌ها (اسپک پیاده‌سازی)
- Button: primary (گرادیان + glow در hover، ارتفاع ۴۰، radius md)، ghost (شیشه‌ای)، danger. حالت loading: اسپینر ۱۶ + غیرفعال.
- Input: لیبل شناور، حاشیه glass، focus ring 2px brand/40؛ خطا: border danger + متن ۱۲ زیر فیلد؛ ورودی کد ملی dir=ltr با ماسک نمایشی.
- Card/StatCard: شیشه‌ای؛ عدد display با FD؛ sparkline SVG کوچک ۷روزه با گرادیان brand.
- Kanban: ستون‌ها با header رنگی مرحله (جدول ۸)؛ کارت: نام، موبایل mono، برچسب منبع (آیکون تلفن برای voice_call)؛
  Drag: ghost با scale 1.03 و چرخش 1deg، drop با spring 200ms؛ کیبورد: Tab بین کارت‌ها، Ctrl+جهت = جابه‌جایی.
- Calendar (شمسی): گرید ماه، هفته از شنبه، امروز ring برند؛ روز انتخاب‌شده surface روشن‌تر؛
  نمای روز: ستون منابع، چیپ نوبت با رنگ وضعیت، رزرو جدید با pulse یک‌باره؛ ساعت‌ها mono.
- Table: هدر چسبان، hover ردیف glass، empty-state تصویردار، skeleton شیمر ۱.۲s.
- Toast: شیشه‌ای + نوار رنگی وضعیت، aria-live=polite، ماندگاری ۴s، stack حداکثر ۳.
- Modal: backdrop blur 8px + dim 40%؛ ورود scale .96→1؛ Esc و کلیک بیرون می‌بندد (به‌جز فرم‌های دارای تغییر).
- CommandPalette: Ctrl+K؛ جستجوی سرنخ/نوبت/صفحه؛結果 با آیکون و میان‌بر؛ ستون فقرات «حس حرفه‌ای».
- Badge/Status: pill با bg رنگ@12% + متن رنگ کامل (متن فارسی جدول ۸).
- EmptyState: SVG خطی مینیمال + یک CTA («اولین سرنخ را بساز»).
- Sidebar: راست، جمع‌شونده ۷۲px↔۲۶۴px، آیکون Lucide، آیتم فعال نوار گرادیانی ۳px.

## ۷. چیدمان صفحات
```text
┌──────────────────────────────────────────────┬─────────┐
│  Topbar: جستجو Ctrl+K · زنگ رویدادها · آواتار │         │
├──────────────────────────────────────────────┤ Sidebar │
│  4× StatCard (تماس/نوبت/سرنخ/تبدیل)          │  راست   │
│  ┌───────────────┬─────────────────────────┐ │ داشبورد │
│  │ تقویم امروز   │  فید زنده تماس‌ها (SSE) │ │ سرنخ‌ها │
│  │ (چیپ نوبت)    │  کارت ورود با انیمیشن   │ │ تقویم   │
│  └───────────────┴─────────────────────────┘ │ تنظیمات │
└──────────────────────────────────────────────┴─────────┘
```
صفحه سرنخ‌ها: کانبان تمام‌عرض + فیلتر بالا. صفحه تقویم: سوییچ ماه/هفته/روز + پنل کناری جزئیات نوبت.

## ۸. نگاشت وضعیت/مرحله به رنگ و متن
| کلید API | متن فارسی | رنگ |
|---|---|---|
| new / contacted / qualified | جدید / در تماس / واجد شرایط | violet / brand / cyan |
| won / lost | موفق / ناموفق | success / danger |
| pending_identity | در انتظار تکمیل اطلاعات | warning |
| confirmed / completed | تأییدشده / انجام‌شده | success / text-secondary |
| cancelled / no_show | لغوشده / عدم حضور | danger / muted |

## ۹. لحظات «Wow» (چک‌لیست دمو)
1. ورود: aurora آرام متحرک (۲۰s loop) + count-up چهار KPI
2. تماس شبیه‌سازی‌شده → toast + کارت فید با slide-in و pulse حلقه‌ای
3. رزرو صوتی → چیپ نوبت روی تقویم «ظاهر» می‌شود (SSE)
4. تأیید هویت پیامکی → چیپ از warning به success با transition رنگ ۳۰۰ms
5. Drag کانبان با spring + ثبت خودکار تایم‌لاین
6. سوییچ Tenant در دمو: تم accent عوض می‌شود (آبی کلینیک / بنفش املاک) — نمایش بصری ایزولاسیون

## ۱۰. دسترس‌پذیری و کیفیت
کنتراست متن ≥ 4.5:1؛ focus-visible همه‌جا؛ ناوبری کامل کیبورد؛ aria-live برای toast؛
هدف ۶۰fps (انیمیشن‌ها فقط transform/opacity)؛ تصاویر SVG؛ حالت آفلاین دسکتاپ با داده seed.