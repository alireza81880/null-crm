//! Calendar page: Jalali month grid (week starts Saturday) + selected day panel + booking modal.

use chrono::{Duration, NaiveDate, Utc};
use dioxus::prelude::*;
use serde_json::{json, Value};

use crate::api;
use crate::components::{EmptyState, ErrorBanner, Loading, Modal};
use crate::format::{
    appointment_status_label, fa, jalali_full_date, jalali_short, source_label, tehran_today,
    time_hhmm,
};
use crate::icons::Icon;
use crate::state::{AppCtx, ToastKind};

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}

fn name_by_id(list: &[Value], id: &str) -> String {
    list.iter()
        .find(|item| item.get("id").and_then(|v| v.as_str()) == Some(id))
        .and_then(|item| item.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("—")
        .to_string()
}

/// Tehran local date (YYYY-MM-DD) of an RFC3339 UTC timestamp.
fn local_date_key(iso: &str) -> String {
    match crate::format::parse_utc(iso) {
        Some(dt) => dt
            .with_timezone(&crate::format::null_crm_server_tz())
            .date_naive()
            .format("%Y-%m-%d")
            .to_string(),
        None => String::new(),
    }
}

fn month_bounds(jy: i32, jm: u8) -> Option<(NaiveDate, NaiveDate)> {
    let first = null_crm_shared::jalali::jalali_to_gregorian(jy, jm, 1)?;
    let days = null_crm_shared::jalali::jalali_month_length(jy, jm);
    Some((first, first + Duration::days(i64::from(days) - 1)))
}

async fn run_action(ctx: AppCtx, path: String, body: Value, ok_msg: String) {
    let mut c = ctx;
    match api::post(c, &path, body).await {
        Ok(_) => {
            c.toast(ToastKind::Success, ok_msg);
            c.bump();
        }
        Err(e) => {
            c.toast(ToastKind::Error, e.message);
        }
    }
}

#[component]
pub fn Calendar() -> Element {
    let mut ctx = use_context::<AppCtx>();
    let today = tehran_today();
    let (ty, tm, _td) = null_crm_shared::jalali::gregorian_to_jalali(today);

    let mut view_year = use_signal(|| ty);
    let mut view_month = use_signal(|| tm);
    let mut selected_date = use_signal(|| today);

    let mut appointments = use_signal(Vec::<Value>::new);
    let mut services = use_signal(Vec::<Value>::new);
    let mut resources = use_signal(Vec::<Value>::new);
    let mut loading = use_signal(|| true);
    let mut error = use_signal(|| Option::<String>::None);

    // booking modal
    let mut show_booking = use_signal(|| false);
    let mut book_service = use_signal(String::new);
    let mut book_resource = use_signal(String::new);
    let mut book_date = use_signal(|| today.format("%Y-%m-%d").to_string());
    let mut book_start_at = use_signal(String::new);
    let mut book_slots = use_signal(Vec::<Value>::new);
    let mut book_slots_loading = use_signal(|| false);
    let mut book_phone = use_signal(String::new);
    let mut book_first_name = use_signal(String::new);
    let mut book_last_name = use_signal(String::new);
    let mut book_national_id = use_signal(String::new);
    let mut book_notes = use_signal(String::new);
    let mut book_error = use_signal(|| Option::<String>::None);
    let mut book_alternatives = use_signal(Vec::<Value>::new);
    let mut book_loading = use_signal(|| false);

    // Load catalog once (and refresh on live events).
    use_effect(move || {
        let _ = ctx.data_version.read();
        spawn(async move {
            if let Ok(v) = api::get(ctx, "/services").await {
                services.set(v.as_array().cloned().unwrap_or_default());
            }
            if let Ok(v) = api::get(ctx, "/resources").await {
                resources.set(v.as_array().cloned().unwrap_or_default());
            }
        });
    });

    // Load the appointments of the visible Jalali month.
    use_effect(move || {
        let jy = *view_year.read();
        let jm = *view_month.read();
        let _ = ctx.data_version.read();
        spawn(async move {
            loading.set(true);
            error.set(None);
            match month_bounds(jy, jm) {
                Some((first, last)) => {
                    let path = format!(
                        "/appointments?date_from={}&date_to={}&limit=100",
                        first.format("%Y-%m-%d"),
                        last.format("%Y-%m-%d")
                    );
                    match api::get(ctx, &path).await {
                        Ok(body) => {
                            appointments.set(body["data"].as_array().cloned().unwrap_or_default())
                        }
                        Err(e) => error.set(Some(e.message)),
                    }
                }
                None => error.set(Some("تاریخ ماه نامعتبر است".to_string())),
            }
            loading.set(false);
        });
    });

    // When the booking modal opens and no service is chosen yet, pick the first active one.
    use_effect(move || {
        if show_booking() && book_service.read().is_empty() {
            if let Some(first) = services.read().iter().find(|s| s["active"] == true) {
                book_service.set(str_of(first, "id").to_string());
            }
        }
    });

    // Load availability for the booking modal whenever service/resource/date changes.
    use_effect(move || {
        if !show_booking() {
            return;
        }
        let service_id = book_service.read().clone();
        if service_id.is_empty() {
            return;
        }
        let resource_id = book_resource.read().clone();
        let date = book_date.read().clone();
        let _ = ctx.data_version.read();
        spawn(async move {
            book_slots_loading.set(true);
            let mut path = format!("/availability?service_id={service_id}&date={date}");
            if !resource_id.is_empty() {
                path.push_str(&format!("&resource_id={resource_id}"));
            }
            match api::get(ctx, &path).await {
                Ok(body) => {
                    book_slots.set(body["slots"].as_array().cloned().unwrap_or_default());
                }
                Err(e) => {
                    book_slots.set(vec![]);
                    book_error.set(Some(e.message));
                }
            }
            book_slots_loading.set(false);
        });
    });

    // ----- derived data for the month grid -----
    let jy = *view_year.read();
    let jm = *view_month.read();
    let selected = *selected_date.read();
    let selected_key = selected.format("%Y-%m-%d").to_string();
    let appts_snapshot = appointments.read().clone();
    let services_snapshot = services.read().clone();
    let resources_snapshot = resources.read().clone();

    let first_greg = null_crm_shared::jalali::jalali_to_gregorian(jy, jm, 1).unwrap_or(today);
    let first_weekday = i64::from(null_crm_shared::jalali::weekday_index(first_greg));
    let grid_start = first_greg - Duration::days(first_weekday);
    let month_title = format!(
        "{} {}",
        null_crm_shared::jalali::JALALI_MONTHS
            .get(usize::from(jm.saturating_sub(1)))
            .copied()
            .unwrap_or(""),
        fa(&jy.to_string())
    );

    let day_appts: Vec<Value> = appts_snapshot
        .iter()
        .filter(|a| local_date_key(str_of(a, "start_at")) == selected_key)
        .cloned()
        .collect();

    let open_booking: Callback<()> = Callback::new(move |_| {
        let date = *selected_date.read();
        book_date.set(date.format("%Y-%m-%d").to_string());
        book_start_at.set(String::new());
        book_error.set(None);
        book_alternatives.set(vec![]);
        book_phone.set(String::new());
        book_first_name.set(String::new());
        book_last_name.set(String::new());
        book_national_id.set(String::new());
        book_notes.set(String::new());
        book_resource.set(String::new());
        if let Some(first) = services.read().iter().find(|s| s["active"] == true) {
            book_service.set(str_of(first, "id").to_string());
        }
        show_booking.set(true);
    });

    let book_date_label = NaiveDate::parse_from_str(book_date.read().trim(), "%Y-%m-%d")
        .map(jalali_full_date)
        .unwrap_or_default();

    // Deduplicate available slots by start time for the booking chips.
    let slot_groups: Vec<(String, bool)> = {
        let mut groups: Vec<(String, bool)> = vec![];
        for slot in book_slots.read().iter() {
            let start = str_of(slot, "start_at").to_string();
            let available = slot
                .get("available")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            match groups.iter_mut().find(|(s, _)| *s == start) {
                Some((_, any)) => *any = *any || available,
                None => groups.push((start, available)),
            }
        }
        groups
    };

    let active_services: Vec<Value> = services_snapshot
        .iter()
        .filter(|s| s["active"] == true)
        .cloned()
        .collect();
    let selected_service_id = book_service.read().clone();
    let linked_resources: Vec<Value> = resources_snapshot
        .iter()
        .filter(|r| {
            r.get("service_ids")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .any(|s| s.as_str() == Some(selected_service_id.as_str()))
                })
                .unwrap_or(false)
        })
        .cloned()
        .collect();

    rsx! {
        div { class: "page",
            div { class: "page-head",
                div {
                    h1 { class: "page-title", "تقویم" }
                    p { class: "page-sub", "تقویم شمسی — هفته از شنبه؛ نوبت‌ها با رنگ وضعیت نمایش داده می‌شوند" }
                }
                div { class: "page-actions",
                    button { class: "btn btn-ghost", r#type: "button", onclick: move |_| { selected_date.set(today); let (y, m, _) = null_crm_shared::jalali::gregorian_to_jalali(today); view_year.set(y); view_month.set(m); },
                        Icon { name: "clock", size: 16 }
                        "امروز"
                    }
                    button { class: "btn btn-primary", r#type: "button", onclick: move |_| open_booking.call(()), Icon { name: "plus", size: 17 } "رزرو نوبت جدید" }
                }
            }

            if let Some(err) = error.read().as_ref() {
                ErrorBanner { message: err.clone() }
            }

            div { class: "calendar-grid",
                // ---------------- Month grid ----------------
                section { class: "panel glass", aria_label: "تقویم ماه",
                    div { class: "calendar-head",
                        div { class: "calendar-month-title", "{month_title}" }
                        div { class: "calendar-nav",
                            button {
                                class: "btn-icon",
                                r#type: "button",
                                aria_label: "ماه قبل",
                                onclick: move |_| {
                                    let m = *view_month.read();
                                    if m == 1 { view_month.set(12); let y = *view_year.read(); view_year.set(y - 1); } else { view_month.set(m - 1); }
                                },
                                Icon { name: "chevron-right", size: 18 }
                            }
                            button {
                                class: "btn-icon",
                                r#type: "button",
                                aria_label: "ماه بعد",
                                onclick: move |_| {
                                    let m = *view_month.read();
                                    if m == 12 { view_month.set(1); let y = *view_year.read(); view_year.set(y + 1); } else { view_month.set(m + 1); }
                                },
                                Icon { name: "chevron-left", size: 18 }
                            }
                        }
                    }
                    div { class: "weekday-row",
                        for (i, name) in null_crm_shared::jalali::WEEKDAY_NAMES.iter().enumerate() {
                            div { key: "{name}", class: if i == 6 { "weekday-cell friday" } else { "weekday-cell" }, "{name}" }
                        }
                    }
                    div { class: "month-grid",
                        for i in 0..42i64 {
                            {
                                let date = grid_start + Duration::days(i);
                                let (cy, cm, _cd) = null_crm_shared::jalali::gregorian_to_jalali(date);
                                let in_month = cy == jy && cm == jm;
                                let key = date.format("%Y-%m-%d").to_string();
                                let day_items: Vec<&Value> = appts_snapshot.iter().filter(|a| local_date_key(str_of(a, "start_at")) == key).collect();
                                let count = day_items.len();
                                let statuses: Vec<String> = day_items.iter().map(|a| str_of(a, "status").to_string()).collect();
                                let is_today = date == today;
                                let is_selected = date == selected;
                                let is_friday = i % 7 == 6;
                                let mut classes = vec!["day-cell"];
                                if !in_month { classes.push("other-month"); }
                                if is_today { classes.push("today"); }
                                if is_selected { classes.push("selected"); }
                                if is_friday { classes.push("friday"); }
                                let class = classes.join(" ");
                                let (_, _, cday) = null_crm_shared::jalali::gregorian_to_jalali(date);
                                rsx! {
                                    button {
                                        key: "{key}",
                                        r#type: "button",
                                        class: "{class}",
                                        aria_label: format!("{} {}", jalali_full_date(date), if count > 0 { format!("- {} نوبت", fa(&count.to_string())) } else { String::new() }),
                                        onclick: move |_| selected_date.set(date),
                                        if count > 0 { span { class: "day-count", "{fa(&count.to_string())}" } }
                                        span { class: "day-num", "{fa(&cday.to_string())}" }
                                        div { class: "day-dots",
                                            for (idx, status) in statuses.iter().take(4).enumerate() {
                                                span { key: "{idx}", class: "day-dot {status}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if loading() {
                        Loading { label: "در حال بارگذاری نوبت‌های ماه…" }
                    }
                }

                // ---------------- Selected day panel ----------------
                section { class: "panel glass", aria_label: "نوبت‌های روز انتخاب‌شده",
                    div { class: "day-panel-title",
                        div {
                            div { class: "panel-title", Icon { name: "calendar", size: 18 } span { "{jalali_full_date(selected)}" } }
                            div { class: "panel-hint", "{fa(&day_appts.len().to_string())} نوبت" }
                        }
                        button { class: "btn btn-ghost btn-sm", r#type: "button", onclick: move |_| open_booking.call(()), Icon { name: "plus", size: 15 } "نوبت جدید" }
                    }
                    if day_appts.is_empty() {
                        EmptyState {
                            title: "این روز نوبتی ندارد".to_string(),
                            body: "برای این روز نوبت جدیدی رزرو کنید یا روز دیگری را از تقویم انتخاب کنید.".to_string(),
                            icon: "calendar",
                            action_label: "رزرو نوبت جدید".to_string(),
                            on_action: Some(EventHandler::new(move |_| open_booking.call(()))),
                        }
                    } else {
                        div { class: "list-stack",
                            for appt in day_appts.iter() {
                                {
                                    let id = str_of(appt, "id").to_string();
                                    let start = str_of(appt, "start_at").to_string();
                                    let end = str_of(appt, "end_at").to_string();
                                    let status = str_of(appt, "status").to_string();
                                    let source = str_of(appt, "source").to_string();
                                    let service = name_by_id(&services_snapshot, str_of(appt, "service_id"));
                                    let resource = name_by_id(&resources_snapshot, str_of(appt, "resource_id"));
                                    let first_name = appt.get("customer_first_name").and_then(|v| v.as_str()).unwrap_or("مهمان").to_string();
                                    let last_name = appt.get("customer_last_name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                    let masked = appt.get("national_id_masked").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                    let phone = str_of(appt, "customer_phone").to_string();
                                    let notes = appt.get("notes").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                    let id_cancel = id.clone();
                                    let id_conf = id.clone();
                                    let id_done = id.clone();
                                    let id_noshow = id.clone();
                                    let id_resend = id.clone();
                                    let is_pending = status == "pending_identity";
                                    let is_confirmed = status == "confirmed";
                                    let can_cancel = matches!(status.as_str(), "pending_identity" | "confirmed" | "no_show");
                                    let full_name = format!("{first_name} {last_name}").trim().to_string();
                                    rsx! {
                                        div { key: "{id}", class: "appt-card {status}",
                                            div { class: "appt-card-head",
                                                span { class: "appt-card-time", dir: "ltr", "{time_hhmm(&start)} – {time_hhmm(&end)}" }
                                                span { class: "badge badge-{status}", "{appointment_status_label(&status)}" }
                                            }
                                            div { class: "appt-card-title", "{service}" }
                                            div { class: "appt-card-sub",
                                                span { Icon { name: "leads", size: 12 } " {full_name}" }
                                                span { class: "mono", dir: "ltr", "{phone}" }
                                                span { Icon { name: "building", size: 12 } " {resource}" }
                                                span { class: if source == "voice_agent" { "tag tag-voice" } else { "tag tag-staff" }, "{source_label(&source)}" }
                                                if !masked.is_empty() {
                                                    span { class: "mono", dir: "ltr", "کد ملی: {masked}" }
                                                }
                                            }
                                            if !notes.is_empty() {
                                                div { class: "feed-summary", "{notes}" }
                                            }
                                            div { class: "appt-card-actions",
                                                if is_pending {
                                                    button {
                                                        class: "btn btn-ghost btn-xs",
                                                        r#type: "button",
                                                        onclick: move |_| {
                                                            let path = format!("/appointments/{id_conf}/status");
                                                            spawn(async move { run_action(ctx, path, json!({ "status": "confirmed" }), "نوبت به‌صورت دستی تأیید شد".to_string()).await; });
                                                        },
                                                        Icon { name: "check", size: 13 }
                                                        "تأیید دستی"
                                                    }
                                                    button {
                                                        class: "btn btn-ghost btn-xs",
                                                        r#type: "button",
                                                        onclick: move |_| {
                                                            let path = format!("/appointments/{id_resend}/identity-link");
                                                            spawn(async move { run_action(ctx, path, json!({}), "لینک هویت دوباره ارسال شد".to_string()).await; });
                                                        },
                                                        Icon { name: "send", size: 13 }
                                                        "ارسال مجدد لینک"
                                                    }
                                                }
                                                if is_confirmed {
                                                    button {
                                                        class: "btn btn-ghost btn-xs",
                                                        r#type: "button",
                                                        onclick: move |_| {
                                                            let path = format!("/appointments/{id_done}/status");
                                                            spawn(async move { run_action(ctx, path, json!({ "status": "completed" }), "نوبت انجام‌شده ثبت شد".to_string()).await; });
                                                        },
                                                        Icon { name: "check-circle", size: 13 }
                                                        "انجام شد"
                                                    }
                                                    button {
                                                        class: "btn btn-ghost btn-xs",
                                                        r#type: "button",
                                                        onclick: move |_| {
                                                            let path = format!("/appointments/{id_noshow}/status");
                                                            spawn(async move { run_action(ctx, path, json!({ "status": "no_show" }), "عدم حضور ثبت شد".to_string()).await; });
                                                        },
                                                        Icon { name: "alert", size: 13 }
                                                        "عدم حضور"
                                                    }
                                                }
                                                if can_cancel {
                                                    button {
                                                        class: "btn btn-danger btn-xs",
                                                        r#type: "button",
                                                        onclick: move |_| {
                                                            let path = format!("/appointments/{id_cancel}/cancel");
                                                            spawn(async move { run_action(ctx, path, json!({ "reason": "لغو از پنل تقویم" }), "نوبت لغو شد".to_string()).await; });
                                                        },
                                                        Icon { name: "x", size: 13 }
                                                        "لغو نوبت"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // ---------------- Booking modal ----------------
        if show_booking() {
            Modal {
                title: "رزرو نوبت جدید",
                wide: true,
                on_close: move |_| show_booking.set(false),
                form {
                    class: "form-stack",
                    onsubmit: move |evt| {
                        evt.prevent_default();
                        if book_loading() { return; }
                        book_error.set(None);
                        book_alternatives.set(vec![]);
                        let service_id = book_service.read().clone();
                        if service_id.is_empty() {
                            book_error.set(Some("خدمت را انتخاب کنید.".to_string()));
                            return;
                        }
                        let start_at = book_start_at.read().clone();
                        if start_at.is_empty() {
                            book_error.set(Some("یکی از بازه‌های زمانی آزاد را انتخاب کنید.".to_string()));
                            return;
                        }
                        let phone = book_phone.read().trim().to_string();
                        if phone.len() != 11 {
                            book_error.set(Some("شماره موبایل مشتری باید ۱۱ رقم و با ۰۹ شروع شود.".to_string()));
                            return;
                        }
                        let resource_id = book_resource.read().clone();
                        let first_name = book_first_name.read().trim().to_string();
                        let last_name = book_last_name.read().trim().to_string();
                        let national_id = book_national_id.read().trim().to_string();
                        let notes = book_notes.read().trim().to_string();

                        let mut payload = json!({
                            "service_id": service_id,
                            "customer_phone": phone,
                            "start_at": start_at,
                        });
                        if !resource_id.is_empty() { payload["resource_id"] = json!(resource_id); }
                        if !first_name.is_empty() { payload["customer_first_name"] = json!(first_name); }
                        if !last_name.is_empty() { payload["customer_last_name"] = json!(last_name); }
                        if !national_id.is_empty() { payload["national_id"] = json!(national_id); }
                        if !notes.is_empty() { payload["notes"] = json!(notes); }

                        spawn(async move {
                            book_loading.set(true);
                            match api::post(ctx, "/appointments", payload).await {
                                Ok(created) => {
                                    book_loading.set(false);
                                    show_booking.set(false);
                                    let mut c = ctx;
                                    c.toast(ToastKind::Success, format!("نوبت برای {} ثبت شد", created["customer_first_name"].as_str().unwrap_or("مشتری")));
                                    ctx.bump();
                                }
                                Err(e) => {
                                    book_loading.set(false);
                                    book_error.set(Some(e.message));
                                    if e.code == "slot_taken" {
                                        let alts = serde_json::to_value(&e.alternatives)
                                            .ok()
                                            .and_then(|v| v.as_array().cloned())
                                            .unwrap_or_default();
                                        book_alternatives.set(alts);
                                        book_start_at.set(String::new());
                                    }
                                }
                            }
                        });
                    },
                    div { class: "form-row",
                        div { class: "field",
                            label { r#for: "book-service", "خدمت" }
                            select {
                                id: "book-service",
                                class: "input",
                                onchange: move |e| { book_service.set(e.value()); book_start_at.set(String::new()); },
                                for s in active_services.iter() {
                                    option {
                                        key: "{str_of(s, \"id\")}",
                                        value: "{str_of(s, \"id\")}",
                                        selected: selected_service_id == str_of(s, "id"),
                                        "{str_of(s, \"name\")} · {fa(&s[\"duration_min\"].as_i64().unwrap_or(0).to_string())} دقیقه"
                                    }
                                }
                            }
                        }
                        div { class: "field",
                            label { r#for: "book-resource", "منبع" }
                            select {
                                id: "book-resource",
                                class: "input",
                                onchange: move |e| { book_resource.set(e.value()); book_start_at.set(String::new()); },
                                option { value: "", selected: book_resource.read().is_empty(), "اولین منبع آزاد (خودکار)" }
                                for r in linked_resources.iter() {
                                    {
                                        let rid = str_of(r, "id").to_string();
                                        rsx! {
                                            option {
                                                key: "{rid}",
                                                value: "{rid}",
                                                selected: *book_resource.read() == rid,
                                                "{str_of(r, \"name\")}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    div { class: "form-row",
                        div { class: "field",
                            label { r#for: "book-date", "تاریخ نوبت" }
                            input {
                                id: "book-date",
                                class: "input",
                                r#type: "date",
                                value: "{book_date}",
                                onchange: move |e| {
                                    book_date.set(e.value());
                                    book_start_at.set(String::new());
                                    if let Ok(d) = NaiveDate::parse_from_str(e.value().trim(), "%Y-%m-%d") {
                                        selected_date.set(d);
                                        let (y, m, _) = null_crm_shared::jalali::gregorian_to_jalali(d);
                                        view_year.set(y);
                                        view_month.set(m);
                                    }
                                },
                            }
                            div { class: "field-hint", "{book_date_label}" }
                        }
                        div { class: "field",
                            label { "بازه‌های زمانی" }
                            if book_slots_loading() {
                                Loading { label: "در حال دریافت اسلات‌های آزاد…" }
                            } else if slot_groups.is_empty() {
                                div { class: "field-hint", "برای این روز اسلاتی تعریف نشده است؛ روز یا خدمت دیگری را امتحان کنید." }
                            } else {
                                div { class: "slot-chips",
                                    for (start, available) in slot_groups.iter() {
                                        {
                                            let value = start.clone();
                                            let selected_slot = book_start_at.read().as_str() == start.as_str();
                                            rsx! {
                                                button {
                                                    key: "{start}",
                                                    r#type: "button",
                                                    class: if selected_slot { "slot-chip selected" } else { "slot-chip" },
                                                    disabled: !available,
                                                    onclick: move |_| book_start_at.set(value.clone()),
                                                    "{time_hhmm(start)}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if !book_alternatives.read().is_empty() {
                        div { class: "field",
                            div { class: "field-label", "این زمان هم‌اکنون رزرو شده است. نزدیک‌ترین زمان‌های آزاد:" }
                            div { class: "slot-chips",
                                for alt in book_alternatives.read().iter() {
                                    {
                                        let start = str_of(alt, "start_at").to_string();
                                        let value = start.clone();
                                        rsx! {
                                            button {
                                                key: "{start}",
                                                r#type: "button",
                                                class: "slot-chip",
                                                onclick: move |_| book_start_at.set(value.clone()),
                                                "{time_hhmm(&start)} · {jalali_short(utc_date(&start))}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    div { class: "form-row",
                        div { class: "field",
                            label { r#for: "book-phone", "شماره موبایل مشتری" }
                            input {
                                id: "book-phone",
                                class: "input input-ltr",
                                r#type: "tel",
                                maxlength: "11",
                                placeholder: "09151110031",
                                dir: "ltr",
                                value: "{book_phone}",
                                oninput: move |e| book_phone.set(e.value()),
                            }
                        }
                        div { class: "field",
                            label { r#for: "book-first", "نام" }
                            input {
                                id: "book-first",
                                class: "input",
                                r#type: "text",
                                placeholder: "زهرا",
                                maxlength: "60",
                                value: "{book_first_name}",
                                oninput: move |e| book_first_name.set(e.value()),
                            }
                        }
                    }
                    div { class: "form-row",
                        div { class: "field",
                            label { r#for: "book-last", "نام خانوادگی (اختیاری)" }
                            input {
                                id: "book-last",
                                class: "input",
                                r#type: "text",
                                placeholder: "رضایی",
                                maxlength: "64",
                                value: "{book_last_name}",
                                oninput: move |e| book_last_name.set(e.value()),
                            }
                        }
                        div { class: "field",
                            label { r#for: "book-nid", "کد ملی (اختیاری)" }
                            input {
                                id: "book-nid",
                                class: "input input-ltr",
                                r#type: "text",
                                inputmode: "numeric",
                                maxlength: "10",
                                placeholder: "0012345679",
                                dir: "ltr",
                                value: "{book_national_id}",
                                oninput: move |e| book_national_id.set(e.value()),
                            }
                        }
                    }
                    div { class: "field",
                        label { r#for: "book-notes", "یادداشت" }
                        textarea {
                            id: "book-notes",
                            class: "input",
                            placeholder: "توضیح کوتاه برای همکاران پذیرش…",
                            maxlength: "1000",
                            value: "{book_notes}",
                            oninput: move |e| book_notes.set(e.value()),
                        }
                    }
                    if let Some(err) = book_error.read().as_ref() {
                        ErrorBanner { message: err.clone() }
                    }
                    div { class: "page-actions", style: "justify-content: flex-end",
                        button { class: "btn btn-ghost", r#type: "button", onclick: move |_| show_booking.set(false), "انصراف" }
                        button {
                            class: "btn btn-primary",
                            r#type: "submit",
                            disabled: book_loading(),
                            if book_loading() { span { class: "spin", Icon { name: "loader", size: 15 } } }
                            "ثبت نوبت"
                        }
                    }
                }
            }
        }
    }
}

/// Tehran local date of an RFC3339 timestamp.
fn utc_date(iso: &str) -> NaiveDate {
    crate::format::parse_utc(iso)
        .map(|dt| {
            dt.with_timezone(&crate::format::null_crm_server_tz())
                .date_naive()
        })
        .unwrap_or_else(tehran_today)
}

#[allow(dead_code)]
fn _utc_now() -> chrono::DateTime<Utc> {
    Utc::now()
}
