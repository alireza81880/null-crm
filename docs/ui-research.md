# تحقیق UI — Null CRM v0.1 (داشبورد، Command Palette، Toast، آیکون‌ها، حرکت)

این سند خروجی تحقیق کوتاه قبل از به‌روزرسانی UI است و همان یافته‌ها در کد اعمال شده‌اند.

## توصیه (تصمیم نهایی)

UI را روی سه اصل بازطراحی کردیم:
1. **Command Palette یک combobox/listbox واقعی باشد** (طبق الگوی WAI-ARIA APG): `↑/↓` بین همه گزینه‌ها (صفحه‌ها + سرنخ‌ها) بچرخد، `Enter` باز کند، `Esc` ببندد و `aria-activedescendant` روی گزینه فعال باشد.
2. **Modals/Drawerها با `Esc` بسته شوند** و فوکوس اولیه داخل دیالوگ برود (الگوی Dialog Modal APG).
3. **حرکت‌ها کوتاه، قابل‌قطع و با `ease-out` باشند** و آیکون‌ها مجموعه‌ای اختصاصی با زبان طراحی واحد (گرید ۲۴×۲۴، استروک ۱٫۷۵، r گوشه‌های ثابت، دو-تون) داشته باشند.

## یافته‌ها

| یافته | چه کسی انجام می‌دهد | از کجا می‌دانم | برای ما |
|---|---|---|---|
| Focus در پاپ‌آپ combobox باید روی input بماند و با `aria-activedescendant` و `aria-selected` مدیریت شود؛ `Down/Up` حرکت و `Enter` انتخاب و `Escape` بستن است | W3C WAI-ARIA APG — Combobox Pattern | مستندات رسمی W3C (https://www.w3.org/WAI/ARIA/apg/patterns/combobox/) | دقیقاً در `CommandPalette` پیاده شد: نقش `combobox` روی input، `listbox/option`، چرخش با `↑/↓`، `Enter`، `Esc` و راهنمای کلید در پایین پالت |
| دیالوگ مودال باید در باز شدن فوکوس را داخل خود ببرد، با `Esc` بسته شود و `role="dialog"` + `aria-modal="true"` داشته باشد | W3C WAI-ARIA APG — Dialog (Modal) Pattern | مستندات رسمی W3C (https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/) | `Modal` کامپوننت مشترک: فوکوس روی اولین کنترل فرم، بستن با `Esc`، `role="dialog"`/`aria-modal`؛ Drawer سرنخ هم با `Esc` بسته می‌شود |
| Command menu با کلید `⌘K/Ctrl+K` باز می‌شود، آیتم‌ها `data-selected` دارند و `Enter` فعال را باز می‌کند؛ آیتم زیر اشاره‌گر فعال می‌شود | `cmdk` (Vercel Command Menu) | README رسمی پروژه (https://github.com/pacocoursey/cmdk) | الگوی `e.key === 'k' && (ctrlKey || metaKey)` + `onmouseenter` برای هم‌گام‌کردن آیتم فعال با ماوس |
| Toastها به‌صورت پیش‌فرض ۴ ثانیه می‌مانند، در تب مخفی متوقف می‌شوند، تا ۳ عدد روی هم دیده می‌شوند و انیمیشن خروج ۲۰۰ms دارد؛ enter/exit با transition هستند نه keyframe تا قابل قطع باشند؛ `aria-live="polite"` و حذف حرکت با `prefers-reduced-motion` | `sonner` (Emil Kowalski) | سورس‌کد رسمی: `TOAST_LIFETIME = 4000`، `VISIBLE_TOASTS_AMOUNT = 3`، `TIME_BEFORE_UNMOUNT = 200` (https://github.com/emilkowalski/sonner — `src/index.tsx`, `src/styles.css`) | Toastها ۴۰۰۰ms ماندگاری + ۲۰۰ms انیمیشن خروج (`toast-leaving`)، حداکثر ۳ پایلر، `role="status"`/`aria-live="polite"` و ساخت‌نشدن از `spawn` غیرقابل‌قطع |
| مدت‌های استاندارد حرکت UI: short4=200ms، medium1=250ms، medium2=300ms، medium4=400ms؛ منحنی standard: `cubic-bezier(0.2, 0, 0, 1)` و emphasized decelerate: `cubic-bezier(0.05, 0.7, 0.1, 1)` | Google Material 3 | فایل توکن رسمی: `tokens/versions/latest/sass/_md-sys-motion.scss` (https://github.com/material-components/material-web) | تعریف توکن‌های `--motion-fast/base/medium/slow/toast` و `--ease-out`/`--ease-out-expo` در `aurora.css` و استفاده در page، modal، toast، drawer، کارت‌ها و stagger |
| آیکون‌ها: بوم ۲۴×۲۴، حاشیه امن ۱px، استروک ۲px با caps/joins گرد، شعاع گوشه ثابت (۲px برای اشکال ≥ ۸px و ۱px برای کوچک‌تر)، حداقل ۲px فاصله بین اجزا، وزن بصری و مرکزیت بصری یکدست | Lucide Design Language | صفحه رسمی طراحی Lucide (https://lucide.dev/guide/design/icon-design-guide) | مجموعه اختصاصی «Null Aurora» با بوم ۲۴×۲۴، استروک ۱٫۷۵، r=2/3، حداکثر ~۵ المان در هر آیکون و یک «نقطه Null» به‌عنوان امضای مجموعه |
| آیکون‌های Duotone از دو لایه تشکیل می‌شوند: لایه پس‌زمینه (رنگ پرکننده کم‌رنگ) + لایه پیش‌زمینه (خطوط) | Phosphor Icons | README رسمی (https://github.com/phosphor-icons/core) — بخش «Duotone icons rely on overlaying two glyphs» | لایه‌های `fill="currentColor" fill-opacity="0.08..0.12" stroke="none"` در آیکون‌های کلیدی (داشبورد، تقویم، تلفن، پیام، سپر و…) |
| ناوبری ماوس در drag & drop برای همه ممکن نیست؛ باید جایگزین کیبورد و اعلان برای assistive technology فراهم شود | Atlassian Pragmatic drag and drop | صفحه رسمی (https://atlassian.design/components/pragmatic-drag-and-drop/about) — بخش «Optional assistive technology controls» | جابه‌جایی با `Ctrl + ←/→`، دکمه‌های «انتقال به …» روی کارت، و `role="status" aria-live="polite"` که انتقال را اعلام می‌کند |

## چه چیزی را کنار گذاشتیم

- **Drag & drop کتابخانه‌ای (pragmatic-drag-and-drop / dnd-kit)**: وابستگی JS سنگین در یک UI Rust/Dioxus؛ به‌جایش HTML5 drag + دکمه‌های کیبورد/لمسی پیاده شد.
- **سوایپ برای بستن Toast و stacking سه‌لایه کامل Sonner**: برای داشبورد دسکتاپ/تبلت اولویت ندارد؛ Toastها ساده و خوانا با انیمیشن خروج حذف می‌شوند.
- **چیدمان تودرتوی Sonner و pause در تب مخفی**: نیاز به مدیریت پیچیده‌تر تایمر داشت و در دموی ۱۵۰ ثانیه‌ای اثری ندارد.
- **مجموعه آیکون آماده (Lucide/Phosphor به‌صورت مستقیم)**: چون درخواست «آیکون اختصاصی» بود، فقط قواعد طراحی آن‌ها الگو گرفت و شکل‌ها دست‌ساز هستند.

## چه چیزهایی را نتوانستم بررسی کنم

- **Material 3 صفحه Motion**: صفحه اصلی JavaScript-محور بود و محتوای متنی برنگشت؛ به‌جای آن فایل توکن رسمی ریپوی `material-web` خوانده شد (منبع دقیق‌تر اعداد).
- **Sonner در عمل داخل یک اپ**: به‌جای اجرای React، سورس و مقاله رسمی Emil Kowalski خوانده شد (`src/index.tsx`، `src/styles.css`، `emilkowal.ski/ui/building-a-toast-component`).
- **Benchmark واقعی FPS روی دستگاه هدف**: در این محیط فقط با Chrome خودکار تست شد، نه با دستگاه واقعی لمسی؛ `prefers-reduced-motion` و breakpointها در Chrome بررسی شدند.
