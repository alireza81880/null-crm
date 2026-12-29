//! Settings: tenant general, services, resources + business hours, staff, webhooks, audit, demo SMS.

use dioxus::prelude::*;
use null_crm_shared::dto::{Role, SERVICE_DURATIONS, WEBHOOK_EVENTS};

use serde_json::{json, Value};

use crate::api;
use crate::components::{EmptyState, ErrorBanner, Loading};
use crate::format::{event_label, fa, relative_time, role_label, truncate, urlencode};
use crate::icons::Icon;
use crate::state::{AppCtx, ToastKind};

const TABS: [(&str, &str, &str); 7] = [
    ("general", "عمومی", "settings"),
    ("services", "خدمات", "sparkles"),
    ("resources", "منابع و ساعات کاری", "calendar"),
    ("users", "کارکنان", "leads"),
    ("webhooks", "وب‌هوک", "link"),
    ("audit", "ممیزی", "shield"),
    ("sms", "پیامک‌های دمو", "message"),
];

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}

#[component]
pub fn Settings() -> Element {
    let mut tab = use_signal(|| "general".to_string());
    let current = tab.read().clone();

    rsx! {
        div { class: "page",
            div { class: "page-head",
                div {
                    h1 { class: "page-title", "تنظیمات" }
                    p { class: "page-sub", "کسب‌وکار، خدمات، منابع، کارکنان، وب‌هوک‌ها و ممیزی" }
                }
            }
            div { class: "tabs", role: "tablist", aria_label: "بخش‌های تنظیمات",
                for (key, label, icon) in TABS {
                    button {
                        key: "{key}",
                        r#type: "button",
                        role: "tab",
                        aria_selected: if current == key { "true" } else { "false" },
                        class: if current == key { "tab active" } else { "tab" },
                        onclick: move |_| tab.set(key.to_string()),
                        Icon { name: icon, size: 15 }
                        "{label}"
                    }
                }
            }
            TabContent { tab: current }
        }
    }
}

#[component]
fn TabContent(tab: String) -> Element {
    match tab.as_str() {
        "services" => rsx! { ServicesTab {} },
        "resources" => rsx! { ResourcesTab {} },
        "users" => rsx! { UsersTab {} },
        "webhooks" => rsx! { WebhooksTab {} },
        "audit" => rsx! { AuditTab {} },
        "sms" => rsx! { SmsTab {} },
        _ => rsx! { GeneralTab {} },
    }
}

// ===========================================================================
// General
// ===========================================================================

#[component]
fn GeneralTab() -> Element {
    let mut ctx = use_context::<AppCtx>();
    let mut name = use_signal(String::new);
    let mut sms_sender = use_signal(String::new);
    let mut reminder_hours = use_signal(|| "24".to_string());
    let mut loading = use_signal(|| true);
    let mut saving = use_signal(|| false);
    let mut error = use_signal(|| Option::<String>::None);

    let is_owner = ctx.role() == Some(Role::Owner);

    use_effect(move || {
        let _ = ctx.data_version.read();
        spawn(async move {
            loading.set(true);
            error.set(None);
            match api::get(ctx, "/tenant").await {
                Ok(t) => {
                    name.set(s(&t, "name").to_string());
                    sms_sender.set(
                        t["settings"]["sms_sender"]
                            .as_str()
                            .unwrap_or("")
                            .to_string(),
                    );
                    reminder_hours.set(
                        t["settings"]["reminder_hours_before"]
                            .as_i64()
                            .unwrap_or(24)
                            .to_string(),
                    );
                }
                Err(e) => error.set(Some(e.message)),
            }
            loading.set(false);
        });
    });

    let slug = ctx.tenant().map(|t| t.slug).unwrap_or_default();
    let vertical = ctx.tenant().map(|t| t.vertical).unwrap_or_default();
    let tz = ctx.tenant().map(|t| t.timezone).unwrap_or_default();

    rsx! {
        div { class: "settings-grid",
            section { class: "panel glass",
                div { class: "panel-head",
                    div { class: "panel-title", Icon { name: "settings", size: 18 } span { "اطلاعات کسب‌وکار" } }
                }
                if loading() {
                    Loading {}
                } else {
                    form {
                        class: "form-stack",
                        onsubmit: move |evt| {
                            evt.prevent_default();
                            if saving() || !is_owner { return; }
                            let trimmed = name.read().trim().to_string();
                            if trimmed.is_empty() {
                                error.set(Some("نام کسب‌وکار را وارد کنید.".to_string()));
                                return;
                            }
                            let hours: i64 = reminder_hours.read().trim().parse().unwrap_or(0);
                            if !(1..=72).contains(&hours) {
                                error.set(Some("ساعت یادآور باید بین ۱ تا ۷۲ باشد.".to_string()));
                                return;
                            }
                            let sender = sms_sender.read().trim().to_string();
                            let payload = json!({
                                "name": trimmed,
                                "settings": { "sms_sender": sender, "reminder_hours_before": hours }
                            });
                            spawn(async move {
                                saving.set(true);
                                error.set(None);
                                match api::patch(ctx, "/tenant", payload).await {
                                    Ok(t) => {
                                        saving.set(false);
                                        let parsed: Option<null_crm_shared::dto::Tenant> = serde_json::from_value(t).ok();
                                        if let Some(tenant) = parsed {
                                            ctx.session.write().tenant = Some(tenant);
                                        }
                                        ctx.toast(ToastKind::Success, "تنظیمات کسب‌وکار ذخیره شد");
                                    }
                                    Err(e) => {
                                        saving.set(false);
                                        error.set(Some(e.message));
                                    }
                                }
                            });
                        },
                        if !is_owner {
                            div { class: "login-hint", Icon { name: "lock", size: 15 } span { "فقط مالک کسب‌وکار می‌تواند این تنظیمات را تغییر دهد." } }
                        }
                        div { class: "field",
                            label { r#for: "tenant-name", "نام کسب‌وکار" }
                            input {
                                id: "tenant-name",
                                class: "input",
                                r#type: "text",
                                disabled: !is_owner,
                                value: "{name}",
                                oninput: move |e| name.set(e.value()),
                            }
                        }
                        div { class: "form-row",
                            div { class: "field",
                                label { r#for: "tenant-sender", "نام فرستنده پیامک" }
                                input {
                                    id: "tenant-sender",
                                    class: "input",
                                    r#type: "text",
                                    placeholder: "NullCRM",
                                    disabled: !is_owner,
                                    value: "{sms_sender}",
                                    oninput: move |e| sms_sender.set(e.value()),
                                }
                            }
                            div { class: "field",
                                label { r#for: "tenant-reminder", "یادآور پیامکی (ساعت قبل نوبت)" }
                                input {
                                    id: "tenant-reminder",
                                    class: "input input-ltr",
                                    r#type: "number",
                                    min: "1",
                                    max: "72",
                                    disabled: !is_owner,
                                    value: "{reminder_hours}",
                                    oninput: move |e| reminder_hours.set(e.value()),
                                }
                            }
                        }
                        if let Some(err) = error.read().as_ref() {
                            ErrorBanner { message: err.clone() }
                        }
                        div { class: "page-actions",
                            button {
                                class: "btn btn-primary",
                                r#type: "submit",
                                disabled: !is_owner || saving(),
                                if saving() { span { class: "spin", Icon { name: "loader", size: 15 } } }
                                "ذخیره تغییرات"
                            }
                        }
                    }
                }
            }
            section { class: "panel glass",
                div { class: "panel-head",
                    div { class: "panel-title", Icon { name: "info", size: 18 } span { "مشخصات سامانه" } }
                }
                div { class: "detail-grid",
                    div { class: "detail-cell",
                        div { class: "detail-label", "شناسه یکتای کسب‌وکار (slug)" }
                        div { class: "detail-value mono", dir: "ltr", "{slug}" }
                    }
                    div { class: "detail-cell",
                        div { class: "detail-label", "حوزه فعالیت" }
                        div { class: "detail-value",
                            {match vertical.as_str() { "clinic" => "کلینیک", "real_estate" => "املاک", "hotel" => "هتل", _ => "سایر" }}
                        }
                    }
                    div { class: "detail-cell",
                        div { class: "detail-label", "منطقه زمانی" }
                        div { class: "detail-value mono", dir: "ltr", "{tz}" }
                    }
                    div { class: "detail-cell",
                        div { class: "detail-label", "نقش شما" }
                        div { class: "detail-value", {ctx.role().map(|r| role_label(r.as_str())).unwrap_or("")} }
                    }
                }
                div { class: "login-hint", Icon { name: "shield", size: 15 }
                    span { "ایزولاسیون داده هر کسب‌وکار در سطح دیتابیس (Row-Level Security) تضمین شده است." }
                }
            }
        }
    }
}

// ===========================================================================
// Services
// ===========================================================================

#[component]
fn ServicesTab() -> Element {
    let mut ctx = use_context::<AppCtx>();
    let mut services = use_signal(Vec::<Value>::new);
    let mut loading = use_signal(|| true);
    let mut error = use_signal(|| Option::<String>::None);
    let mut edit_id = use_signal(|| Option::<String>::None);
    let mut name = use_signal(String::new);
    let mut duration = use_signal(|| "30".to_string());
    let mut buffer = use_signal(|| "0".to_string());
    let mut active = use_signal(|| true);
    let mut saving = use_signal(|| false);
    let mut form_error = use_signal(|| Option::<String>::None);

    let can_manage = matches!(ctx.role(), Some(Role::Owner) | Some(Role::Manager));

    use_effect(move || {
        let _ = ctx.data_version.read();
        spawn(async move {
            loading.set(true);
            error.set(None);
            match api::get(ctx, "/services").await {
                Ok(v) => services.set(v.as_array().cloned().unwrap_or_default()),
                Err(e) => error.set(Some(e.message)),
            }
            loading.set(false);
        });
    });

    let reset_form: Callback<()> = Callback::new(move |_| {
        edit_id.set(None);
        name.set(String::new());
        duration.set("30".to_string());
        buffer.set("0".to_string());
        active.set(true);
        form_error.set(None);
    });

    rsx! {
        div { class: "settings-grid",
            section { class: "panel glass",
                div { class: "panel-head",
                    div { class: "panel-title", Icon { name: "sparkles", size: 18 } span { "خدمات" } }
                    span { class: "panel-hint", "{fa(&services.read().len().to_string())} خدمت" }
                }
                if let Some(err) = error.read().as_ref() {
                    ErrorBanner { message: err.clone() }
                }
                if loading() {
                    Loading {}
                } else if services.read().is_empty() {
                    EmptyState {
                        title: "هنوز خدمتی تعریف نشده است".to_string(),
                        body: "با تعریف خدمت، مدت و بافر آن، اسلات‌های نوبت‌دهی محاسبه می‌شوند.".to_string(),
                        icon: "sparkles",
                    }
                } else {
                    div { class: "list-stack",
                        for svc in services.read().iter() {
                            {
                                let id = s(svc, "id").to_string();
                                let svc_name = s(svc, "name").to_string();
                                let dur = svc["duration_min"].as_i64().unwrap_or(0);
                                let buf = svc["buffer_min"].as_i64().unwrap_or(0);
                                let is_active = svc["active"].as_bool().unwrap_or(false);
                                let edit_id_btn = id.clone();
                                let svc_for_edit = svc.clone();
                                let id_deact = id.clone();
                                rsx! {
                                    div { key: "{id}", class: if is_active { "item-row" } else { "item-row inactive" },
                                        div { class: "item-row-main",
                                            div { class: "item-row-title", "{svc_name}" }
                                            div { class: "item-row-sub", "مدت: {fa(&dur.to_string())} دقیقه · بافر: {fa(&buf.to_string())} دقیقه" }
                                        }
                                        span { class: if is_active { "badge badge-confirmed" } else { "badge badge-completed" },
                                            {if is_active { "فعال" } else { "غیرفعال" }}
                                        }
                                        if can_manage {
                                            button {
                                                class: "btn-icon",
                                                r#type: "button",
                                                aria_label: format!("ویرایش خدمت {svc_name}"),
                                                title: "ویرایش خدمت",
                                                onclick: move |_| {
                                                    let svc = svc_for_edit.clone();
                                                    edit_id.set(Some(edit_id_btn.clone()));
                                                    name.set(s(&svc, "name").to_string());
                                                    duration.set(svc["duration_min"].as_i64().unwrap_or(30).to_string());
                                                    buffer.set(svc["buffer_min"].as_i64().unwrap_or(0).to_string());
                                                    active.set(svc["active"].as_bool().unwrap_or(true));
                                                    form_error.set(None);
                                                },
                                                Icon { name: "edit", size: 16 }
                                            }
                                            if is_active {
                                                button {
                                                    class: "btn-icon",
                                                    r#type: "button",
                                                    aria_label: format!("غیرفعال‌سازی خدمت {svc_name}"),
                                                    title: "غیرفعال‌سازی خدمت",
                                                    onclick: move |_| {
                                                        let id = id_deact.clone();
                                                        spawn(async move {
                                                            match api::delete(ctx, &format!("/services/{id}")).await {
                                                                Ok(_) => { ctx.toast(ToastKind::Success, "خدمت غیرفعال شد"); ctx.bump(); }
                                                                Err(e) => ctx.toast(ToastKind::Error, e.message),
                                                            }
                                                        });
                                                    },
                                                    Icon { name: "trash", size: 16 }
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

            section { class: "panel glass",
                div { class: "panel-head",
                    div { class: "panel-title", Icon { name: "plus", size: 18 }
                        span { {if edit_id.read().is_some() { "ویرایش خدمت" } else { "افزودن خدمت" }} }
                    }
                    if edit_id.read().is_some() {
                        button { class: "btn btn-ghost btn-sm", r#type: "button", onclick: move |_| reset_form.call(()), "انصراف از ویرایش" }
                    }
                }
                if !can_manage {
                    EmptyState {
                        title: "دسترسی محدود".to_string(),
                        body: "فقط مالک یا مدیر می‌تواند خدمات را مدیریت کند.".to_string(),
                        icon: "lock",
                    }
                } else {
                    form {
                        class: "form-stack",
                        onsubmit: move |evt| {
                            evt.prevent_default();
                            if saving() { return; }
                            form_error.set(None);
                            let n = name.read().trim().to_string();
                            let name_len = n.chars().count();
                            if !(2..=80).contains(&name_len) {
                                form_error.set(Some("نام خدمت باید بین ۲ تا ۸۰ کاراکتر باشد.".to_string()));
                                return;
                            }
                            let dur: i32 = match duration.read().trim().parse() { Ok(v) if SERVICE_DURATIONS.contains(&v) => v, _ => { form_error.set(Some("مدت خدمت نامعتبر است.".to_string())); return; } };
                            let buf: i32 = match buffer.read().trim().parse() { Ok(v) if (0..=30).contains(&v) => v, _ => { form_error.set(Some("بافر باید بین ۰ تا ۳۰ دقیقه باشد.".to_string())); return; } };
                            let is_active = active();
                            let current_edit = edit_id.read().clone();
                            let payload = json!({ "name": n, "duration_min": dur, "buffer_min": buf, "active": is_active });
                            spawn(async move {
                                saving.set(true);
                                let result = match &current_edit {
                                    Some(id) => api::patch(ctx, &format!("/services/{id}"), payload).await,
                                    None => api::post(ctx, "/services", payload).await,
                                };
                                saving.set(false);
                                match result {
                                    Ok(_) => {
                                        reset_form.call(());
                                        let mut c = ctx; c.toast(ToastKind::Success, if current_edit.is_some() { "خدمت به‌روزرسانی شد" } else { "خدمت ساخته شد" });
                                        ctx.bump();
                                    }
                                    Err(e) => form_error.set(Some(e.message)),
                                }
                            });
                        },
                        div { class: "field",
                            label { r#for: "svc-name", "نام خدمت" }
                            input { id: "svc-name", class: "input", r#type: "text", placeholder: "معاینه عمومی", value: "{name}", oninput: move |e| name.set(e.value()) }
                        }
                        div { class: "form-row",
                            div { class: "field",
                                label { r#for: "svc-dur", "مدت (دقیقه)" }
                                select { id: "svc-dur", class: "input", onchange: move |e| duration.set(e.value()),
                                    for d in SERVICE_DURATIONS {
                                        option {
                                            key: "{d}",
                                            value: "{d}",
                                            selected: *duration.read() == d.to_string(),
                                            "{fa(&d.to_string())} دقیقه"
                                        }
                                    }
                                }
                            }
                            div { class: "field",
                                label { r#for: "svc-buf", "بافر پس از خدمت (دقیقه)" }
                                input { id: "svc-buf", class: "input input-ltr", r#type: "number", min: "0", max: "30", value: "{buffer}", oninput: move |e| buffer.set(e.value()) }
                            }
                        }
                        label { class: "checkbox-row",
                            input { r#type: "checkbox", checked: active(), onchange: move |e| active.set(e.checked()) }
                            span { "خدمت فعال است" }
                        }
                        if let Some(err) = form_error.read().as_ref() {
                            ErrorBanner { message: err.clone() }
                        }
                        button { class: "btn btn-primary", r#type: "submit", disabled: saving(),
                            if saving() { span { class: "spin", Icon { name: "loader", size: 15 } } }
                            {if edit_id.read().is_some() { "ذخیره تغییرات" } else { "افزودن خدمت" }}
                        }
                    }
                }
            }
        }
    }
}

// ===========================================================================
// Resources + business hours
// ===========================================================================

#[derive(Clone, PartialEq)]
struct HourRow {
    weekday: i32,
    start: String,
    end: String,
    closed: bool,
}

const WEEKDAYS: [(&str, &str); 7] = [
    ("0", "شنبه"),
    ("1", "یکشنبه"),
    ("2", "دوشنبه"),
    ("3", "سه‌شنبه"),
    ("4", "چهارشنبه"),
    ("5", "پنجشنبه"),
    ("6", "جمعه"),
];

#[component]
fn ResourcesTab() -> Element {
    let mut ctx = use_context::<AppCtx>();
    let mut resources = use_signal(Vec::<Value>::new);
    let mut services = use_signal(Vec::<Value>::new);
    let mut loading = use_signal(|| true);
    let mut error = use_signal(|| Option::<String>::None);

    let mut edit_id = use_signal(|| Option::<String>::None);
    let mut name = use_signal(String::new);
    let mut kind = use_signal(|| "person".to_string());
    let mut selected_services = use_signal(Vec::<String>::new);
    let mut saving = use_signal(|| false);
    let mut form_error = use_signal(|| Option::<String>::None);

    // hours editor
    let mut hours_resource_id = use_signal(|| Option::<String>::None);
    let mut hours_resource_name = use_signal(String::new);
    let mut hours = use_signal(Vec::<HourRow>::new);
    let mut hours_loading = use_signal(|| false);
    let mut hours_saving = use_signal(|| false);
    let mut hours_error = use_signal(|| Option::<String>::None);

    let can_manage = matches!(ctx.role(), Some(Role::Owner) | Some(Role::Manager));

    use_effect(move || {
        let _ = ctx.data_version.read();
        spawn(async move {
            loading.set(true);
            error.set(None);
            match api::get(ctx, "/resources").await {
                Ok(v) => resources.set(v.as_array().cloned().unwrap_or_default()),
                Err(e) => error.set(Some(e.message)),
            }
            if let Ok(v) = api::get(ctx, "/services").await {
                services.set(v.as_array().cloned().unwrap_or_default());
            }
            loading.set(false);
        });
    });

    let reset_form: Callback<()> = Callback::new(move |_| {
        edit_id.set(None);
        name.set(String::new());
        kind.set("person".to_string());
        selected_services.set(vec![]);
        form_error.set(None);
    });

    let open_hours: Callback<(String, String)> =
        Callback::new(move |(rid, rname): (String, String)| {
            hours_resource_id.set(Some(rid.clone()));
            hours_resource_name.set(rname);
            hours.set(vec![]);
            hours_error.set(None);
            spawn(async move {
                hours_loading.set(true);
                match api::get(ctx, &format!("/resources/{rid}/hours")).await {
                    Ok(v) => {
                        let rows: Vec<HourRow> = v
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .map(|h| HourRow {
                                        weekday: h["weekday"].as_i64().unwrap_or(0) as i32,
                                        start: s(h, "start_local").to_string(),
                                        end: s(h, "end_local").to_string(),
                                        closed: h["is_closed"].as_bool().unwrap_or(false),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        hours.set(rows);
                    }
                    Err(e) => hours_error.set(Some(e.message)),
                }
                hours_loading.set(false);
            });
        });

    let service_name = |id: &str| -> String {
        services
            .read()
            .iter()
            .find(|x| s(x, "id") == id)
            .map(|x| s(x, "name").to_string())
            .unwrap_or_default()
    };

    rsx! {
        div { class: "form-stack",
            div { class: "settings-grid",
                section { class: "panel glass",
                    div { class: "panel-head",
                        div { class: "panel-title", Icon { name: "calendar", size: 18 } span { "منابع (پزشک، اتاق، کارشناس)" } }
                        span { class: "panel-hint", "{fa(&resources.read().len().to_string())} منبع" }
                    }
                    if let Some(err) = error.read().as_ref() {
                        ErrorBanner { message: err.clone() }
                    }
                    if loading() {
                        Loading {}
                    } else if resources.read().is_empty() {
                        EmptyState {
                            title: "هنوز منبعی تعریف نشده است".to_string(),
                            body: "منبع یعنی شخص یا اتاقی که نوبت روی آن رزرو می‌شود.".to_string(),
                            icon: "calendar",
                        }
                    } else {
                        div { class: "list-stack",
                            for res in resources.read().iter() {
                                {
                                    let id = s(res, "id").to_string();
                                    let rname = s(res, "name").to_string();
                                    let rkind = s(res, "kind").to_string();
                                    let svc_names: Vec<String> = res.get("service_ids").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).map(service_name).filter(|n| !n.is_empty()).collect()).unwrap_or_default();
                                    let res_edit = res.clone();
                                    let id_edit = id.clone();
                                    let id_hours = id.clone();
                                    let rname_hours = rname.clone();
                                    rsx! {
                                        div { key: "{id}", class: "item-row",
                                            div { class: "item-row-main",
                                                div { class: "item-row-title", "{rname}" }
                                                div { class: "item-row-sub",
                                                    {if rkind == "room" { "اتاق" } else { "شخص" }}
                                                    " · خدمات: "
                                                    {if svc_names.is_empty() { "—".to_string() } else { svc_names.join("، ") }}
                                                }
                                            }
                                            if can_manage {
                                                button {
                                                    class: "btn btn-ghost btn-xs",
                                                    r#type: "button",
                                                    aria_label: format!("ویرایش منبع {rname}"),
                                                    onclick: move |_| {
                                                        let res = res_edit.clone();
                                                        edit_id.set(Some(id_edit.clone()));
                                                        name.set(s(&res, "name").to_string());
                                                        kind.set(s(&res, "kind").to_string());
                                                        selected_services.set(res.get("service_ids").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default());
                                                        form_error.set(None);
                                                    },
                                                    Icon { name: "edit", size: 13 }
                                                    "ویرایش"
                                                }
                                                button {
                                                    class: "btn btn-ghost btn-xs",
                                                    r#type: "button",
                                                    aria_label: format!("ساعات کاری منبع {rname}"),
                                                    onclick: move |_| open_hours.call((id_hours.clone(), rname_hours.clone())),
                                                    Icon { name: "clock", size: 13 }
                                                    "ساعات کاری"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                section { class: "panel glass",
                    div { class: "panel-head",
                        div { class: "panel-title", Icon { name: "plus", size: 18 }
                            span { {if edit_id.read().is_some() { "ویرایش منبع" } else { "افزودن منبع" }} }
                        }
                        if edit_id.read().is_some() {
                            button { class: "btn btn-ghost btn-sm", r#type: "button", onclick: move |_| reset_form.call(()), "انصراف از ویرایش" }
                        }
                    }
                    if !can_manage {
                        EmptyState { title: "دسترسی محدود".to_string(), body: "فقط مالک یا مدیر می‌تواند منابع را مدیریت کند.".to_string(), icon: "lock" }
                    } else {
                        form {
                            class: "form-stack",
                            onsubmit: move |evt| {
                                evt.prevent_default();
                                if saving() { return; }
                                form_error.set(None);
                                let n = name.read().trim().to_string();
                                if n.is_empty() {
                                    form_error.set(Some("نام منبع را وارد کنید.".to_string()));
                                    return;
                                }
                                let payload = json!({
                                    "name": n,
                                    "kind": kind.read().clone(),
                                    "service_ids": selected_services.read().clone(),
                                });
                                let current_edit = edit_id.read().clone();
                                spawn(async move {
                                    saving.set(true);
                                    let result = match &current_edit {
                                        Some(id) => api::patch(ctx, &format!("/resources/{id}"), payload).await,
                                        None => api::post(ctx, "/resources", payload).await,
                                    };
                                    saving.set(false);
                                    match result {
                                        Ok(_) => {
                                            reset_form.call(());
                                            let mut c = ctx; c.toast(ToastKind::Success, if current_edit.is_some() { "منبع به‌روزرسانی شد" } else { "منبع ساخته شد" });
                                            ctx.bump();
                                        }
                                        Err(e) => form_error.set(Some(e.message)),
                                    }
                                });
                            },
                            div { class: "form-row",
                                div { class: "field",
                                    label { r#for: "res-name", "نام منبع" }
                                    input { id: "res-name", class: "input", r#type: "text", placeholder: "دکتر سارا رضایی", value: "{name}", oninput: move |e| name.set(e.value()) }
                                }
                                div { class: "field",
                                    label { r#for: "res-kind", "نوع" }
                                    select { id: "res-kind", class: "input", onchange: move |e| kind.set(e.value()),
                                        option { value: "person", selected: kind.read().as_str() == "person", "شخص" }
                                        option { value: "room", selected: kind.read().as_str() == "room", "اتاق" }
                                    }
                                }
                            }
                            div { class: "field",
                                div { class: "field-label", "خدمات قابل ارائه" }
                                if services.read().is_empty() {
                                    div { class: "field-hint", "ابتدا از تب «خدمات» خدمتی تعریف کنید." }
                                } else {
                                    div { class: "kanban-filters",
                                        for svc in services.read().iter() {
                                            {
                                                let sid = s(svc, "id").to_string();
                                                let sname = s(svc, "name").to_string();
                                                let checked = selected_services.read().contains(&sid);
                                                let sid_click = sid.clone();
                                                rsx! {
                                                    button {
                                                        key: "{sid}",
                                                        r#type: "button",
                                                        class: if checked { "filter-chip active" } else { "filter-chip" },
                                                        onclick: move |_| {
                                                            let sid = sid_click.clone();
                                                            let mut list = selected_services.write();
                                                            if let Some(pos) = list.iter().position(|x| *x == sid) { list.remove(pos); } else { list.push(sid); }
                                                        },
                                                        if checked { Icon { name: "check", size: 13 } }
                                                        "{sname}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(err) = form_error.read().as_ref() {
                                ErrorBanner { message: err.clone() }
                            }
                            button { class: "btn btn-primary", r#type: "submit", disabled: saving(),
                                if saving() { span { class: "spin", Icon { name: "loader", size: 15 } } }
                                {if edit_id.read().is_some() { "ذخیره تغییرات" } else { "افزودن منبع" }}
                            }
                        }
                    }
                }
            }

            if let Some(rid) = hours_resource_id.read().clone() {
                section { class: "panel glass", aria_label: "ساعات کاری",
                    div { class: "panel-head",
                        div { class: "panel-title", Icon { name: "clock", size: 18 }
                            span { "ساعات کاری منبع: {hours_resource_name}" }
                        }
                        div { class: "page-actions",
                            button { class: "btn btn-ghost btn-sm", r#type: "button", onclick: move |_| hours_resource_id.set(None), "بستن" }
                        }
                    }
                    if hours_loading() {
                        Loading { label: "در حال بارگذاری ساعات کاری…" }
                    } else {
                        div { class: "form-stack",
                            if hours.read().is_empty() {
                                div { class: "field-hint", "برای این منبع هیچ بازه کاری تعریف نشده است. یک بازه اضافه کنید." }
                            }
                            for (idx, row) in hours.read().iter().enumerate() {
                                {
                                    let row_current = row.clone();
                                    let mut update = move |next: HourRow| {
                                        let mut list = hours.write();
                                        if idx < list.len() { list[idx] = next; }
                                    };
                                    rsx! {
                                        div { key: "{idx}", class: "hours-row",
                                            select {
                                                class: "input",
                                                aria_label: "روز هفته",
                                                onchange: {
                                                    let mut row0 = row_current.clone();
                                                    move |e| {
                                                        row0.weekday = e.value().parse().unwrap_or(0);
                                                        update(row0.clone());
                                                    }
                                                },
                                                for (val, label) in WEEKDAYS {
                                                    option {
                                                        key: "{val}",
                                                        value: "{val}",
                                                        selected: row.weekday.to_string() == val,
                                                        "{label}"
                                                    }
                                                }
                                            }
                                            input {
                                                class: "input input-ltr",
                                                r#type: "time",
                                                aria_label: "ساعت شروع",
                                                value: "{row.start}",
                                                onchange: move |e| { let mut r = hours.read()[idx].clone(); r.start = e.value(); hours.write()[idx] = r; },
                                            }
                                            input {
                                                class: "input input-ltr",
                                                r#type: "time",
                                                aria_label: "ساعت پایان",
                                                value: "{row.end}",
                                                onchange: move |e| { let mut r = hours.read()[idx].clone(); r.end = e.value(); hours.write()[idx] = r; },
                                            }
                                            label { class: "checkbox-row",
                                                input {
                                                    r#type: "checkbox",
                                                    checked: row.closed,
                                                    onchange: move |e| { let mut r = hours.read()[idx].clone(); r.closed = e.checked(); hours.write()[idx] = r; },
                                                }
                                                span { "تعطیل" }
                                            }
                                            button {
                                                class: "btn-icon",
                                                r#type: "button",
                                                aria_label: "حذف بازه",
                                                onclick: move |_| { hours.write().remove(idx); },
                                                Icon { name: "trash", size: 15 }
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(err) = hours_error.read().as_ref() {
                                ErrorBanner { message: err.clone() }
                            }
                            div { class: "page-actions",
                                button {
                                    class: "btn btn-ghost btn-sm",
                                    r#type: "button",
                                    onclick: move |_| hours.write().push(HourRow { weekday: 0, start: "09:00".to_string(), end: "13:00".to_string(), closed: false }),
                                    Icon { name: "plus", size: 14 }
                                    "افزودن بازه"
                                }
                                button {
                                    class: "btn btn-primary btn-sm",
                                    r#type: "button",
                                    disabled: hours_saving(),
                                    onclick: {
                                        let rid = rid.clone();
                                        move |_| {
                                            let rid = rid.clone();
                                            let rows = hours.read().clone();
                                            spawn(async move {
                                                hours_saving.set(true);
                                                hours_error.set(None);
                                                let payload: Vec<Value> = rows.iter().map(|r| json!({
                                                    "weekday": r.weekday,
                                                    "start_local": r.start,
                                                    "end_local": r.end,
                                                    "is_closed": r.closed,
                                                })).collect();
                                                match api::put(ctx, &format!("/resources/{rid}/hours"), Value::Array(payload)).await {
                                                    Ok(v) => {
                                                        let updated: Vec<HourRow> = v.as_array().map(|arr| arr.iter().map(|h| HourRow {
                                                            weekday: h["weekday"].as_i64().unwrap_or(0) as i32,
                                                            start: s(h, "start_local").to_string(),
                                                            end: s(h, "end_local").to_string(),
                                                            closed: h["is_closed"].as_bool().unwrap_or(false),
                                                        }).collect()).unwrap_or_default();
                                                        hours.set(updated);
                                                        hours_saving.set(false);
                                                        let mut c = ctx; c.toast(ToastKind::Success, "ساعات کاری ذخیره شد");
                                                        ctx.bump();
                                                    }
                                                    Err(e) => { hours_saving.set(false); hours_error.set(Some(e.message)); }
                                                }
                                            });
                                        }
                                    },
                                    if hours_saving() { span { class: "spin", Icon { name: "loader", size: 15 } } }
                                    "ذخیره ساعات کاری"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

// ===========================================================================
// Users
// ===========================================================================

#[component]
fn UsersTab() -> Element {
    let mut ctx = use_context::<AppCtx>();
    let mut users = use_signal(Vec::<Value>::new);
    let mut loading = use_signal(|| true);
    let mut error = use_signal(|| Option::<String>::None);
    let mut full_name = use_signal(String::new);
    let mut phone = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut role = use_signal(|| "staff".to_string());
    let mut saving = use_signal(|| false);
    let mut form_error = use_signal(|| Option::<String>::None);

    let can_manage = ctx.role().map(|r| r.can_manage_users()).unwrap_or(false);
    let is_owner = ctx.role() == Some(Role::Owner);
    let current_user_id = ctx.user().map(|u| u.id).unwrap_or_default();

    use_effect(move || {
        let _ = ctx.data_version.read();
        if !can_manage {
            loading.set(false);
            return;
        }
        spawn(async move {
            loading.set(true);
            error.set(None);
            match api::get(ctx, "/users").await {
                Ok(v) => users.set(v.as_array().cloned().unwrap_or_default()),
                Err(e) => error.set(Some(e.message)),
            }
            loading.set(false);
        });
    });

    if !can_manage {
        return rsx! {
            div { class: "panel glass",
                EmptyState { title: "دسترسی محدود".to_string(), body: "فقط مالک یا مدیر می‌تواند کارکنان را ببیند و مدیریت کند.".to_string(), icon: "lock" }
            }
        };
    }

    rsx! {
        div { class: "settings-grid",
            section { class: "panel glass",
                div { class: "panel-head",
                    div { class: "panel-title", Icon { name: "leads", size: 18 } span { "کارکنان" } }
                    span { class: "panel-hint", "{fa(&users.read().len().to_string())} کاربر" }
                }
                if let Some(err) = error.read().as_ref() {
                    ErrorBanner { message: err.clone() }
                }
                if loading() {
                    Loading {}
                } else {
                    div { class: "list-stack",
                        for u in users.read().iter() {
                            {
                                let uid = s(u, "id").to_string();
                                let uname = s(u, "full_name").to_string();
                                let uphone = s(u, "phone").to_string();
                                let urole = s(u, "role").to_string();
                                let uactive = u["active"].as_bool().unwrap_or(true);
                                let is_self = uid == current_user_id.to_string();
                                let display_name = if is_self { format!("{uname} (شما)") } else { uname.clone() };
                                rsx! {
                                    div { key: "{uid}", class: if uactive { "item-row" } else { "item-row inactive" },
                                        div { class: "avatar avatar-sm", "{crate::format::initials(&uname)}" }
                                        div { class: "item-row-main",
                                            div { class: "item-row-title", "{display_name}" }
                                            div { class: "item-row-sub mono", dir: "ltr", "{uphone}" }
                                        }
                                        span { class: "badge badge-role-{urole}", "{role_label(&urole)}" }
                                        if is_owner {
                                            select {
                                                class: "input",
                                                style: "width: 128px",
                                                aria_label: format!("نقش {uname}"),
                                                onchange: {
                                                    let uid = uid.clone();
                                                    let old_role = urole.clone();
                                                    move |e| {
                                                        let new_role = e.value();
                                                        let uid = uid.clone();
                                                        if new_role == old_role { return; }
                                                        spawn(async move {
                                                            match api::patch(ctx, &format!("/users/{uid}/role"), json!({ "role": new_role })).await {
                                                                Ok(_) => { let mut c = ctx; c.toast(ToastKind::Success, "نقش کاربر تغییر کرد"); ctx.bump(); }
                                                                Err(e) => { let mut c = ctx; c.toast(ToastKind::Error, e.message); ctx.bump(); }
                                                            }
                                                        });
                                                    }
                                                },
                                                for (val, label) in [("owner", "مالک"), ("manager", "مدیر"), ("staff", "کارمند"), ("viewer", "بازدیدکننده")] {
                                                    option { key: "{val}", value: "{val}", selected: urole == val, "{label}" }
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
            section { class: "panel glass",
                div { class: "panel-head",
                    div { class: "panel-title", Icon { name: "user-plus", size: 18 } span { "افزودن کاربر" } }
                }
                form {
                    class: "form-stack",
                    onsubmit: move |evt| {
                        evt.prevent_default();
                        if saving() { return; }
                        form_error.set(None);
                        let n = full_name.read().trim().to_string();
                        let p = phone.read().trim().to_string();
                        let pw = password.read().clone();
                        let r = role.read().clone();
                        if n.chars().count() < 2 { form_error.set(Some("نام و نام خانوادگی باید حداقل ۲ کاراکتر باشد.".to_string())); return; }
                        if p.len() != 11 { form_error.set(Some("شماره موبایل باید ۱۱ رقم و با ۰۹ شروع شود.".to_string())); return; }
                        if pw.chars().count() < 8 { form_error.set(Some("رمز عبور باید حداقل ۸ کاراکتر باشد.".to_string())); return; }
                        spawn(async move {
                            saving.set(true);
                            match api::post(ctx, "/users", json!({ "full_name": n, "phone": p, "password": pw, "role": r })).await {
                                Ok(_) => {
                                    saving.set(false);
                                    full_name.set(String::new());
                                    phone.set(String::new());
                                    password.set(String::new());
                                    role.set("staff".to_string());
                                    let mut c = ctx; c.toast(ToastKind::Success, "کاربر جدید ساخته شد");
                                    ctx.bump();
                                }
                                Err(e) => { saving.set(false); form_error.set(Some(e.message)); }
                            }
                        });
                    },
                    div { class: "field",
                        label { r#for: "user-name", "نام و نام خانوادگی" }
                        input { id: "user-name", class: "input", r#type: "text", placeholder: "نگار کریمی", value: "{full_name}", oninput: move |e| full_name.set(e.value()) }
                    }
                    div { class: "field",
                        label { r#for: "user-phone", "شماره موبایل" }
                        input { id: "user-phone", class: "input input-ltr", r#type: "tel", maxlength: "11", placeholder: "09120000005", dir: "ltr", value: "{phone}", oninput: move |e| phone.set(e.value()) }
                    }
                    div { class: "form-row",
                        div { class: "field",
                            label { r#for: "user-pass", "رمز عبور" }
                            input { id: "user-pass", class: "input input-ltr", r#type: "password", placeholder: "حداقل ۸ کاراکتر", dir: "ltr", value: "{password}", oninput: move |e| password.set(e.value()) }
                        }
                        div { class: "field",
                            label { r#for: "user-role", "نقش" }
                            select { id: "user-role", class: "input", onchange: move |e| role.set(e.value()),
                                if is_owner { option { value: "owner", selected: role.read().as_str() == "owner", "مالک" } }
                                option { value: "manager", selected: role.read().as_str() == "manager", "مدیر" }
                                option { value: "staff", selected: role.read().as_str() == "staff", "کارمند" }
                                option { value: "viewer", selected: role.read().as_str() == "viewer", "بازدیدکننده" }
                            }
                        }
                    }
                    if let Some(err) = form_error.read().as_ref() {
                        ErrorBanner { message: err.clone() }
                    }
                    button { class: "btn btn-primary", r#type: "submit", disabled: saving(),
                        if saving() { span { class: "spin", Icon { name: "loader", size: 15 } } }
                        "ساخت کاربر"
                    }
                }
            }
        }
    }
}

// ===========================================================================
// Webhooks
// ===========================================================================

#[component]
fn WebhooksTab() -> Element {
    let mut ctx = use_context::<AppCtx>();
    let mut hooks = use_signal(Vec::<Value>::new);
    let mut loading = use_signal(|| true);
    let mut error = use_signal(|| Option::<String>::None);
    let mut url = use_signal(String::new);
    let mut events = use_signal(Vec::<String>::new);
    let mut saving = use_signal(|| false);
    let mut form_error = use_signal(|| Option::<String>::None);
    let mut created_secret = use_signal(|| Option::<String>::None);

    let is_owner = ctx.role() == Some(Role::Owner);

    use_effect(move || {
        let _ = ctx.data_version.read();
        if !is_owner {
            loading.set(false);
            return;
        }
        spawn(async move {
            loading.set(true);
            error.set(None);
            match api::get(ctx, "/webhooks").await {
                Ok(v) => hooks.set(v.as_array().cloned().unwrap_or_default()),
                Err(e) => error.set(Some(e.message)),
            }
            loading.set(false);
        });
    });

    if !is_owner {
        return rsx! {
            div { class: "panel glass",
                EmptyState { title: "دسترسی محدود".to_string(), body: "فقط مالک کسب‌وکار می‌تواند وب‌هوک‌ها را مدیریت کند.".to_string(), icon: "lock" }
            }
        };
    }

    rsx! {
        div { class: "settings-grid",
            section { class: "panel glass",
                div { class: "panel-head",
                    div { class: "panel-title", Icon { name: "link", size: 18 } span { "وب‌هوک‌های خروجی" } }
                    span { class: "panel-hint", "{fa(&hooks.read().len().to_string())} وب‌هوک" }
                }
                if let Some(secret) = created_secret.read().clone() {
                    div { class: "form-stack",
                        div { class: "login-hint", Icon { name: "alert", size: 15 }
                            span { "این secret فقط یک‌بار نمایش داده می‌شود؛ آن را در مقصد وب‌هوک ذخیره کنید." }
                        }
                        div { class: "secret-box", "{secret}" }
                    }
                }
                if let Some(err) = error.read().as_ref() {
                    ErrorBanner { message: err.clone() }
                }
                if loading() {
                    Loading {}
                } else if hooks.read().is_empty() {
                    EmptyState {
                        title: "هنوز وب‌هوکی ثبت نشده است".to_string(),
                        body: "رویدادهای CRM را با امضای HMAC به سامانه‌های دیگر خود ارسال کنید.".to_string(),
                        icon: "link",
                    }
                } else {
                    div { class: "list-stack",
                        for hook in hooks.read().iter() {
                            {
                                let hid = s(hook, "id").to_string();
                                let hurl = s(hook, "url").to_string();
                                let hactive = hook["active"].as_bool().unwrap_or(false);
                                let hevents: Vec<String> = hook.get("events").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                                rsx! {
                                    div { key: "{hid}", class: if hactive { "item-row" } else { "item-row inactive" },
                                        div { class: "item-row-main",
                                            div { class: "item-row-title mono", dir: "ltr", style: "text-align: left; overflow-wrap: anywhere", "{hurl}" }
                                            div { class: "item-row-sub", {
                                                hevents.iter().map(|e| event_label(e)).collect::<Vec<_>>().join("، ")
                                            } }
                                        }
                                        span { class: if hactive { "badge badge-confirmed" } else { "badge badge-completed" }, {if hactive { "فعال" } else { "غیرفعال" }} }
                                        if hactive {
                                            button {
                                                class: "btn-icon",
                                                r#type: "button",
                                                aria_label: format!("غیرفعال‌سازی وب‌هوک {hurl}"),
                                                onclick: move |_| {
                                                    let hid = hid.clone();
                                                    spawn(async move {
                                                        match api::delete(ctx, &format!("/webhooks/{hid}")).await {
                                                            Ok(_) => { let mut c = ctx; c.toast(ToastKind::Success, "وب‌هوک غیرفعال شد"); ctx.bump(); }
                                                            Err(e) => { let mut c = ctx; c.toast(ToastKind::Error, e.message); }
                                                        }
                                                    });
                                                },
                                                Icon { name: "trash", size: 16 }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            section { class: "panel glass",
                div { class: "panel-head",
                    div { class: "panel-title", Icon { name: "plus", size: 18 } span { "ثبت وب‌هوک جدید" } }
                }
                form {
                    class: "form-stack",
                    onsubmit: move |evt| {
                        evt.prevent_default();
                        if saving() { return; }
                        form_error.set(None);
                        let u = url.read().trim().to_string();
                        let evs = events.read().clone();
                        if u.is_empty() { form_error.set(Some("آدرس وب‌هوک (URL) را وارد کنید.".to_string())); return; }
                        if evs.is_empty() { form_error.set(Some("حداقل یک رویداد انتخاب کنید.".to_string())); return; }
                        spawn(async move {
                            saving.set(true);
                            match api::post(ctx, "/webhooks", json!({ "url": u, "events": evs })).await {
                                Ok(v) => {
                                    saving.set(false);
                                    url.set(String::new());
                                    events.set(vec![]);
                                    created_secret.set(v["secret"].as_str().map(str::to_string));
                                    let mut c = ctx; c.toast(ToastKind::Success, "وب‌هوک ثبت شد");
                                    ctx.bump();
                                }
                                Err(e) => { saving.set(false); form_error.set(Some(e.message)); }
                            }
                        });
                    },
                    div { class: "field",
                        label { r#for: "hook-url", "آدرس مقصد (URL)" }
                        input { id: "hook-url", class: "input input-ltr", r#type: "url", placeholder: "https://example.com/webhook", dir: "ltr", value: "{url}", oninput: move |e| url.set(e.value()) }
                    }
                    div { class: "field",
                        div { class: "field-label", "رویدادها" }
                        div { class: "kanban-filters",
                            for ev in WEBHOOK_EVENTS {
                                {
                                    let selected = events.read().iter().any(|x| x == ev);
                                    let ev_owned = ev.to_string();
                                    rsx! {
                                        button {
                                            key: "{ev}",
                                            r#type: "button",
                                            class: if selected { "filter-chip active" } else { "filter-chip" },
                                            onclick: move |_| {
                                                let ev_owned = ev_owned.clone();
                                                let mut list = events.write();
                                                if let Some(pos) = list.iter().position(|x| *x == ev_owned) { list.remove(pos); } else { list.push(ev_owned); }
                                            },
                                            if selected { Icon { name: "check", size: 13 } }
                                            "{event_label(ev)}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if let Some(err) = form_error.read().as_ref() {
                        ErrorBanner { message: err.clone() }
                    }
                    button { class: "btn btn-primary", r#type: "submit", disabled: saving(),
                        if saving() { span { class: "spin", Icon { name: "loader", size: 15 } } }
                        "ثبت وب‌هوک"
                    }
                }
            }
        }
    }
}

// ===========================================================================
// Audit
// ===========================================================================

#[component]
fn AuditTab() -> Element {
    let ctx = use_context::<AppCtx>();
    let mut entries = use_signal(Vec::<Value>::new);
    let mut loading = use_signal(|| true);
    let mut error = use_signal(|| Option::<String>::None);
    let mut entity_filter = use_signal(|| "all".to_string());
    let mut next_cursor = use_signal(|| Option::<String>::None);
    let mut loading_more = use_signal(|| false);

    let can_view = ctx.role().map(|r| r.can_view_audit()).unwrap_or(false);

    use_effect(move || {
        let entity = entity_filter.read().clone();
        let _ = ctx.data_version.read();
        if !can_view {
            loading.set(false);
            return;
        }
        spawn(async move {
            loading.set(true);
            error.set(None);
            let path = if entity == "all" {
                "/audit?limit=25".to_string()
            } else {
                format!("/audit?limit=25&entity={}", urlencode(&entity))
            };
            match api::get(ctx, &path).await {
                Ok(v) => {
                    entries.set(v["data"].as_array().cloned().unwrap_or_default());
                    next_cursor.set(v["next_cursor"].as_str().map(str::to_string));
                }
                Err(e) => error.set(Some(e.message)),
            }
            loading.set(false);
        });
    });

    if !can_view {
        return rsx! {
            div { class: "panel glass",
                EmptyState { title: "دسترسی محدود".to_string(), body: "فقط مالک یا مدیر می‌تواند ممیزی را مشاهده کند.".to_string(), icon: "lock" }
            }
        };
    }

    rsx! {
        section { class: "panel glass",
            div { class: "panel-head",
                div { class: "panel-title", Icon { name: "shield", size: 18 } span { "ممیزی تغییرات (فقط‌خواندنی)" } }
                div { class: "kanban-filters", role: "group", aria_label: "فیلتر موجودیت",
                    for (val, label) in [("all", "همه"), ("appointment", "نوبت"), ("lead", "سرنخ"), ("user", "کاربر"), ("tenant", "کسب‌وکار"), ("service", "خدمت"), ("resource", "منبع"), ("webhook", "وب‌هوک")] {
                        button {
                            key: "{val}",
                            r#type: "button",
                            class: if entity_filter.read().as_str() == val { "filter-chip active" } else { "filter-chip" },
                            onclick: move |_| entity_filter.set(val.to_string()),
                            "{label}"
                        }
                    }
                }
            }
            if let Some(err) = error.read().as_ref() {
                ErrorBanner { message: err.clone() }
            }
            if loading() {
                Loading {}
            } else if entries.read().is_empty() {
                EmptyState {
                    title: "هنوز رویدادی در ممیزی ثبت نشده است".to_string(),
                    body: "هر تغییر مهم در سرنخ‌ها، نوبت‌ها، کاربران و تنظیمات اینجا ثبت می‌شود.".to_string(),
                    icon: "shield",
                }
            } else {
                div { class: "list-stack",
                    for entry in entries.read().iter() {
                        {
                            let eid = s(entry, "id").to_string();
                            let action = s(entry, "action").to_string();
                            let entity = s(entry, "entity").to_string();
                            let actor_type = s(entry, "actor_type").to_string();
                            let at = s(entry, "at").to_string();
                            let diff = entry.get("diff").cloned().unwrap_or(Value::Null);
                            let diff_text = if diff.is_null() { String::new() } else { serde_json::to_string_pretty(&diff).unwrap_or_default() };
                            let actor_label = match actor_type.as_str() { "user" => "کاربر", "service" => "دستیار صوتی", _ => "سامانه" };
                            rsx! {
                                div { key: "{eid}", class: "audit-row",
                                    div { class: "timeline-icon", Icon { name: "activity", size: 14 } }
                                    div { class: "row-main",
                                        div { class: "detail-value", span { class: "audit-code", "{action}" } span { class: "tag tag-soft", style: "margin-inline-start: 8px", "{entity}" } span { class: "badge", style: "margin-inline-start: 6px", "{actor_label}" } }
                                        div { class: "timeline-time", "{relative_time(&at)}" }
                                        if !diff_text.is_empty() {
                                            div { class: "audit-diff", "{truncate(&diff_text, 600)}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if next_cursor.read().is_some() {
                    div { class: "page-actions", style: "margin-top: 12px; justify-content: center",
                        button {
                            class: "btn btn-ghost btn-sm",
                            r#type: "button",
                            disabled: loading_more(),
                            onclick: move |_| {
                                let cursor = next_cursor.read().clone();
                                let entity = entity_filter.read().clone();
                                if let Some(cur) = cursor {
                                    spawn(async move {
                                        loading_more.set(true);
                                        let mut path = format!("/audit?limit=25&cursor={}", urlencode(&cur));
                                        if entity != "all" { path.push_str(&format!("&entity={}", urlencode(&entity))); }
                                        match api::get(ctx, &path).await {
                                            Ok(v) => {
                                                let more = v["data"].as_array().cloned().unwrap_or_default();
                                                entries.write().extend(more);
                                                next_cursor.set(v["next_cursor"].as_str().map(str::to_string));
                                            }
                                            Err(e) => error.set(Some(e.message)),
                                        }
                                        loading_more.set(false);
                                    });
                                }
                            },
                            "بارگذاری موارد بیشتر"
                        }
                    }
                }
            }
        }
    }
}

// ===========================================================================
// Demo SMS outbox
// ===========================================================================

#[component]
fn SmsTab() -> Element {
    let ctx = use_context::<AppCtx>();
    let mut rows = use_signal(Vec::<Value>::new);
    let mut loading = use_signal(|| true);
    let mut error = use_signal(|| Option::<String>::None);

    use_effect(move || {
        let _ = ctx.data_version.read();
        spawn(async move {
            loading.set(true);
            error.set(None);
            match api::get(ctx, "/dev/sms-outbox").await {
                Ok(v) => rows.set(v.as_array().cloned().unwrap_or_default()),
                Err(e) => error.set(Some(e.message)),
            }
            loading.set(false);
        });
    });

    rsx! {
        section { class: "panel glass",
            div { class: "panel-head",
                div { class: "panel-title", Icon { name: "message", size: 18 } span { "پیامک‌های ارسالی (آداپتور کنسول دمو)" } }
            }
            div { class: "login-hint", Icon { name: "info", size: 15 }
                span { "در محیط تولید این بخش غیرفعال است. در دمو، لینک یک‌بارمصرف تکمیل هویت از همین‌جا باز می‌شود." }
            }
            if let Some(err) = error.read().as_ref() {
                ErrorBanner { message: err.clone() }
            }
            if loading() {
                Loading {}
            } else if rows.read().is_empty() {
                EmptyState {
                    title: "هنوز پیامکی ارسال نشده است".to_string(),
                    body: "پس از رزرو از طریق دستیار صوتی، لینک تکمیل هویت اینجا ظاهر می‌شود.".to_string(),
                    icon: "message",
                }
            } else {
                div { class: "list-stack",
                    for msg in rows.read().iter() {
                        {
                            let id = s(msg, "id").to_string();
                            let body = s(msg, "body").to_string();
                            let kind = s(msg, "kind").to_string();
                            let phone = s(msg, "phone").to_string();
                            let created = s(msg, "created_at").to_string();
                            let link = body.split_whitespace().find(|w| w.starts_with("http")).map(str::to_string);
                            rsx! {
                                div { key: "{id}", class: "item-row",
                                    div { class: "item-row-main",
                                        div { class: "item-row-title", {if kind == "reminder" { "یادآور نوبت" } else { "لینک تکمیل هویت" }} }
                                        div { class: "item-row-sub mono", dir: "ltr", "{phone} · {relative_time(&created)}" }
                                        div { class: "feed-summary", style: "margin-top: 4px", "{body}" }
                                        if let Some(href) = link {
                                            a { class: "btn btn-ghost btn-xs", style: "margin-top: 6px", href: "{href}", target: "_blank", rel: "noopener",
                                                Icon { name: "external", size: 13 }
                                                "بازکردن فرم تکمیل هویت"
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
