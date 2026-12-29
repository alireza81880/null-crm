//! Leads page: Kanban board with drag & drop + keyboard moves, create modal,
//! lead detail drawer with timeline and notes.

use dioxus::prelude::*;
use serde_json::{json, Value};
use wasm_bindgen::closure::Closure;
use web_sys::KeyboardEvent;

use crate::api;
use crate::components::{EmptyState, ErrorBanner, Loading, Modal, WindowKeyListener};
use crate::format::{fa_toman, relative_time, source_label, stage_label, truncate, urlencode};
use crate::icons::Icon;
use crate::state::{AppCtx, ToastKind};

const STAGES: [(&str, &str, &str); 5] = [
    ("new", "جدید", "col-new"),
    ("contacted", "در تماس", "col-contacted"),
    ("qualified", "واجد شرایط", "col-qualified"),
    ("won", "موفق", "col-won"),
    ("lost", "ناموفق", "col-lost"),
];

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}

fn stage_index(stage: &str) -> usize {
    STAGES.iter().position(|(s, _, _)| *s == stage).unwrap_or(0)
}

fn set_lead_stage(list: &mut [Value], id: &str, stage: &str) {
    for item in list.iter_mut() {
        if item.get("id").and_then(|v| v.as_str()) == Some(id) {
            if let Some(obj) = item.as_object_mut() {
                obj.insert("stage".to_string(), Value::String(stage.to_string()));
            }
            break;
        }
    }
}

async fn move_stage(
    ctx: AppCtx,
    mut leads: Signal<Vec<Value>>,
    just_moved: Signal<Option<String>>,
    mut announcement: Signal<String>,
    id: String,
    stage: &'static str,
) {
    let (current_stage, lead_name) = {
        let list = leads.read();
        list.iter()
            .find(|l| l.get("id").and_then(|v| v.as_str()) == Some(id.as_str()))
            .map(|l| {
                (
                    str_of(l, "stage").to_string(),
                    l.get("contact_name")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("بدون نام")
                        .to_string(),
                )
            })
            .unwrap_or_default()
    };
    if current_stage == stage {
        return;
    }
    // optimistic update
    {
        let mut list = leads.write();
        set_lead_stage(&mut list, &id, stage);
    }
    match api::post(
        ctx,
        &format!("/leads/{id}/stage"),
        json!({ "stage": stage }),
    )
    .await
    {
        Ok(_) => {
            let message = format!("سرنخ «{lead_name}» به «{}» منتقل شد", stage_label(stage));
            let mut c = ctx;
            c.toast(ToastKind::Success, message.clone());
            announcement.set(message);
            // Drop-flash animation on the moved card, then clear.
            let mut moved = just_moved;
            moved.set(Some(id));
            let clear_timer = gloo_timers::callback::Timeout::new(450, move || moved.set(None));
            clear_timer.forget();
        }
        Err(e) => {
            if !current_stage.is_empty() {
                let mut list = leads.write();
                set_lead_stage(&mut list, &id, &current_stage);
            }
            let mut c = ctx;
            c.toast(ToastKind::Error, e.message);
        }
    }
}

async fn load_detail(
    ctx: AppCtx,
    id: String,
    mut selected: Signal<Option<Value>>,
    mut timeline: Signal<Vec<Value>>,
    mut loading: Signal<bool>,
) {
    loading.set(true);
    match api::get(ctx, &format!("/leads/{id}")).await {
        Ok(v) => selected.set(Some(v)),
        Err(e) => {
            selected.set(None);
            let mut c = ctx;
            c.toast(ToastKind::Error, e.message);
        }
    }
    match api::get(ctx, &format!("/leads/{id}/timeline")).await {
        Ok(v) => timeline.set(v.as_array().cloned().unwrap_or_default()),
        Err(e) => {
            timeline.set(vec![]);
            let mut c = ctx;
            c.toast(ToastKind::Error, e.message);
        }
    }
    loading.set(false);
}

fn timeline_icon(kind: &str) -> &'static str {
    match kind {
        "note" => "message",
        "stage_change" => "kanban",
        "call" => "phone",
        "appointment" => "calendar",
        "identity" => "shield",
        _ => "activity",
    }
}

#[component]
pub fn Leads() -> Element {
    let mut ctx = use_context::<AppCtx>();
    let mut leads = use_signal(Vec::<Value>::new);
    let mut loading = use_signal(|| true);
    let mut error = use_signal(|| Option::<String>::None);
    let mut query = use_signal(String::new);
    let mut source_filter = use_signal(|| "all".to_string());
    let drag_lead = use_signal(|| Option::<String>::None);
    let mut drag_over = use_signal(|| Option::<String>::None);
    let just_moved = use_signal(|| Option::<String>::None);
    let announcement = use_signal(String::new);

    // create modal state
    let mut show_create = use_signal(|| false);
    let mut create_name = use_signal(String::new);
    let mut create_phone = use_signal(String::new);
    let mut create_source = use_signal(|| "manual".to_string());
    let mut create_tags = use_signal(String::new);
    let mut create_value = use_signal(String::new);
    let mut create_error = use_signal(|| Option::<String>::None);
    let mut create_duplicate = use_signal(|| Option::<String>::None);
    let mut create_loading = use_signal(|| false);

    // detail drawer state
    let mut selected_id = use_signal(|| Option::<String>::None);
    let selected_lead = use_signal(|| Option::<Value>::None);
    let timeline = use_signal(Vec::<Value>::new);
    let detail_loading = use_signal(|| false);
    let mut note_body = use_signal(String::new);
    let mut note_loading = use_signal(|| false);
    let mut detail_version = use_signal(|| 0u64);

    // Escape closes the lead detail drawer (WAI-ARIA dialog pattern).
    use_hook(move || {
        let window = web_sys::window().expect("browser window");
        let cb = Closure::<dyn FnMut(KeyboardEvent)>::new(move |e: KeyboardEvent| {
            if e.key() == "Escape" && selected_id.read().is_some() {
                selected_id.set(None);
            }
        });
        WindowKeyListener::new(window, cb)
    });

    // Load list on filter / live-event changes.
    use_effect(move || {
        let q = query.read().trim().to_string();
        let src = source_filter.read().clone();
        let _ = ctx.data_version.read();
        spawn(async move {
            gloo_timers::future::TimeoutFuture::new(180).await;
            if query.read().trim() != q {
                return;
            }
            loading.set(true);
            error.set(None);
            let mut path = format!("/leads?limit=100&q={}", urlencode(&q));
            if src != "all" {
                path.push_str(&format!("&source={src}"));
            }
            match api::get(ctx, &path).await {
                Ok(body) => {
                    leads.set(body["data"].as_array().cloned().unwrap_or_default());
                }
                Err(e) => error.set(Some(e.message)),
            }
            loading.set(false);
        });
    });

    // Command palette can request a specific lead to open.
    use_effect(move || {
        let focused = *ctx.focus_lead.read();
        if let Some(id) = focused {
            ctx.focus_lead.set(None);
            selected_id.set(Some(id.to_string()));
        }
    });

    // Load the selected lead + timeline (also refresh on live events).
    use_effect(move || {
        let id = selected_id.read().clone();
        let _ = ctx.data_version.read();
        let _ = detail_version.read();
        if let Some(id) = id {
            spawn(async move {
                load_detail(ctx, id, selected_lead, timeline, detail_loading).await;
            });
        }
    });

    let selected_id_val = selected_id.read().clone();
    let total = leads.read().len();
    let has_filter = !query.read().trim().is_empty() || source_filter.read().as_str() != "all";

    rsx! {
        div { class: "page",
            div { class: "sr-only", role: "status", aria_live: "polite", "{announcement}" }
            div { class: "page-head",
                div {
                    h1 { class: "page-title", "سرنخ‌ها" }
                    p { class: "page-sub", "قیف فروش و پذیرش — کارت‌ها را بکشید یا با Ctrl + جهت کیبورد جابه‌جا کنید" }
                }
                div { class: "page-actions",
                    div { class: "kanban-toolbar",
                        div { class: "field lead-search-field",
                            input {
                                class: "input",
                                r#type: "search",
                                aria_label: "جستجوی نام یا موبایل سرنخ",
                                placeholder: "جستجوی نام یا موبایل…",
                                value: "{query}",
                                oninput: move |e| query.set(e.value()),
                            }
                        }
                        div { class: "kanban-filters", role: "group", aria_label: "فیلتر منبع",
                            for (value, label) in [("all", "همه منابع"), ("voice_call", "تماس صوتی"), ("manual", "ثبت دستی"), ("import", "ورود داده")] {
                                {
                                    let is_active = source_filter.read().as_str() == value;
                                    rsx! {
                                        button {
                                            key: "{value}",
                                            r#type: "button",
                                            class: if is_active { "filter-chip active" } else { "filter-chip" },
                                            aria_pressed: if is_active { "true" } else { "false" },
                                            onclick: move |_| source_filter.set(value.to_string()),
                                            "{label}"
                                        }
                                    }
                                }
                            }
                        }
                        button {
                            class: "btn btn-primary",
                            r#type: "button",
                            onclick: move |_| {
                                create_error.set(None);
                                create_duplicate.set(None);
                                show_create.set(true);
                            },
                            Icon { name: "plus", size: 17 }
                            "سرنخ جدید"
                        }
                    }
                }
            }

            if let Some(err) = error.read().as_ref() {
                ErrorBanner { message: err.clone() }
            }

            if loading() && total == 0 {
                Loading { label: "در حال بارگذاری سرنخ‌ها…" }
            } else if total == 0 && !has_filter {
                EmptyState {
                    title: "هنوز سرنخی ثبت نشده است".to_string(),
                    body: "سرنخ‌ها هر تماس یا مشتری بالقوه را تا رسیدن به فروش پیگیری می‌کنند. اولین سرنخ را بسازید یا با دستیار صوتی یک تماس آزمایشی بگیرید.".to_string(),
                    icon: "leads",
                    action_label: "ساخت اولین سرنخ".to_string(),
                    on_action: Some(EventHandler::new(move |_| {
                        create_error.set(None);
                        create_duplicate.set(None);
                        show_create.set(true);
                    })),
                }
            } else if total == 0 && has_filter {
                EmptyState {
                    title: format!("سرنخی مطابق جستجو پیدا نشد"),
                    body: "عبارت جستجو یا فیلتر منبع را تغییر دهید.".to_string(),
                    icon: "search",
                    action_label: "پاک کردن فیلترها".to_string(),
                    on_action: Some(EventHandler::new(move |_| {
                        query.set(String::new());
                        source_filter.set("all".to_string());
                    })),
                }
            } else {
                div { class: "kanban",
                    for (stage, label, col_class) in STAGES {
                        {
                            let stage_leads: Vec<Value> = leads.read().iter().filter(|l| str_of(l, "stage") == stage).cloned().collect();
                            let count = stage_leads.len();
                            let is_over = drag_over.read().as_deref() == Some(stage);
                            rsx! {
                                div {
                                    key: "{stage}",
                                    class: if is_over { format!("kanban-col {col_class} drag-over") } else { format!("kanban-col {col_class}") },
                                    ondragover: move |e| {
                                        e.prevent_default();
                                        drag_over.set(Some(stage.to_string()));
                                    },
                                    ondragleave: move |_| {
                                        if drag_over.read().as_deref() == Some(stage) {
                                            drag_over.set(None);
                                        }
                                    },
                                    ondrop: move |e| {
                                        e.prevent_default();
                                        drag_over.set(None);
                                        if let Some(id) = drag_lead.read().clone() {
                                            spawn(async move {
                                                move_stage(ctx, leads, just_moved, announcement, id, stage).await;
                                            });
                                        }
                                    },
                                    div { class: "kanban-col-head",
                                        span { class: "kanban-col-dot" }
                                        span { class: "kanban-col-title", "{label}" }
                                        span { class: "kanban-col-count", "{crate::format::fa(&count.to_string())}" }
                                    }
                                    div { class: "kanban-cards",
                                        if stage_leads.is_empty() {
                                            div { class: "kanban-empty", "سرنخی در این مرحله نیست" }
                                        }
                                        for lead in stage_leads {
                                            {
                                                let flash = just_moved.read().as_deref() == Some(str_of(&lead, "id"));
                                                rsx! {
                                                    LeadCard {
                                                        key: "{str_of(&lead, \"id\")}",
                                                        lead: lead.clone(),
                                                        leads_signal: leads,
                                                        flash,
                                                        on_open: move |id: String| { selected_id.set(Some(id)); },
                                                        drag_lead,
                                                        on_move: move |(id, target): (String, &'static str)| {
                                                            spawn(async move {
                                                                move_stage(ctx, leads, just_moved, announcement, id, target).await;
                                                            });
                                                        },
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

        // ---------------- Create lead modal ----------------
        if show_create() {
            Modal {
                title: "سرنخ جدید",
                on_close: move |_| show_create.set(false),
                form {
                    class: "form-stack",
                    onsubmit: move |evt| {
                        evt.prevent_default();
                        if create_loading() {
                            return;
                        }
                        create_error.set(None);
                        create_duplicate.set(None);
                        let phone = create_phone.read().trim().to_string();
                        let name = create_name.read().trim().to_string();
                        let source = create_source.read().clone();
                        let tags: Vec<String> = create_tags.read().split([',', '،']).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                        let value_raw = create_value.read().trim().to_string();
                        let value_estimate = if value_raw.is_empty() { None } else {
                            match value_raw.parse::<i64>() {
                                Ok(v) if v >= 0 => Some(v),
                                _ => {
                                    create_error.set(Some("ارزش تخمینی باید عدد صحیح نامنفی باشد.".to_string()));
                                    return;
                                }
                            }
                        };
                        spawn(async move {
                            create_loading.set(true);
                            let mut body = json!({ "phone": phone, "source": source });
                            if !name.is_empty() { body["contact_name"] = json!(name); }
                            if !tags.is_empty() { body["tags"] = json!(tags); }
                            if let Some(v) = value_estimate { body["value_estimate"] = json!(v); }
                            match api::post(ctx, "/leads", body).await {
                                Ok(created) => {
                                    create_loading.set(false);
                                    show_create.set(false);
                                    create_name.set(String::new());
                                    create_phone.set(String::new());
                                    create_tags.set(String::new());
                                    create_value.set(String::new());
                                    create_source.set("manual".to_string());
                                    let mut c = ctx;
                                    c.toast(ToastKind::Success, format!("سرنخ «{}» ساخته شد", created["contact_name"].as_str().unwrap_or("بدون نام")));
                                    ctx.bump();
                                }
                                Err(e) => {
                                    create_loading.set(false);
                                    create_error.set(Some(e.message.clone()));
                                    create_duplicate.set(e.existing_lead_id.clone());
                                }
                            }
                        });
                    },
                    div { class: "form-row",
                        div { class: "field",
                            label { r#for: "lead-name", "نام و نام خانوادگی" }
                            input {
                                id: "lead-name",
                                class: "input",
                                r#type: "text",
                                placeholder: "زهرا موسوی",
                                maxlength: "100",
                                value: "{create_name}",
                                oninput: move |e| create_name.set(e.value()),
                            }
                        }
                        div { class: "field",
                            label { r#for: "lead-phone", "شماره موبایل" }
                            input {
                                id: "lead-phone",
                                class: "input input-ltr",
                                r#type: "tel",
                                maxlength: "11",
                                placeholder: "09151110021",
                                dir: "ltr",
                                value: "{create_phone}",
                                oninput: move |e| create_phone.set(e.value()),
                            }
                        }
                    }
                    div { class: "form-row",
                        div { class: "field",
                            label { r#for: "lead-source", "منبع" }
                            select {
                                id: "lead-source",
                                class: "input",
                                onchange: move |e| create_source.set(e.value()),
                                option { value: "manual", selected: create_source.read().as_str() == "manual", "ثبت دستی" }
                                option { value: "voice_call", selected: create_source.read().as_str() == "voice_call", "تماس صوتی" }
                                option { value: "import", selected: create_source.read().as_str() == "import", "ورود داده" }
                            }
                        }
                        div { class: "field",
                            label { r#for: "lead-value", "ارزش تخمینی (تومان)" }
                            input {
                                id: "lead-value",
                                class: "input input-ltr",
                                r#type: "number",
                                min: "0",
                                placeholder: "2500000",
                                dir: "ltr",
                                value: "{create_value}",
                                oninput: move |e| create_value.set(e.value()),
                            }
                        }
                    }
                    div { class: "field",
                        label { r#for: "lead-tags", "برچسب‌ها (با ویرگول جدا کنید)" }
                        input {
                            id: "lead-tags",
                            class: "input",
                            r#type: "text",
                            placeholder: "جرم‌گیری، اولویت بالا",
                            value: "{create_tags}",
                            oninput: move |e| create_tags.set(e.value()),
                        }
                    }
                    if let Some(err) = create_error.read().as_ref() {
                        ErrorBanner { message: err.clone() }
                    }
                    if let Some(existing) = create_duplicate.read().as_ref() {
                        button {
                            class: "btn btn-ghost btn-sm",
                            r#type: "button",
                            onclick: {
                                let existing = existing.clone();
                                move |_| {
                                    show_create.set(false);
                                    selected_id.set(Some(existing.clone()));
                                }
                            },
                            Icon { name: "eye", size: 15 }
                            "مشاهده سرنخ موجود"
                        }
                    }
                    div { class: "page-actions", style: "justify-content: flex-end",
                        button { class: "btn btn-ghost", r#type: "button", onclick: move |_| show_create.set(false), "انصراف" }
                        button {
                            class: "btn btn-primary",
                            r#type: "submit",
                            disabled: create_loading(),
                            if create_loading() { span { class: "spin", Icon { name: "loader", size: 15 } } }
                            "ساخت سرنخ"
                        }
                    }
                }
            }
        }

        // ---------------- Lead detail drawer ----------------
        if selected_id_val.is_some() {
            div {
                class: "drawer-backdrop",
                onclick: move |_| selected_id.set(None),
            }
            aside { class: "drawer glass", role: "dialog", aria_modal: "true", aria_label: "جزئیات سرنخ",
                {
                    let lead_opt = selected_lead.read().clone();
                    match lead_opt {
                        None => rsx! {
                            div { class: "drawer-head",
                                div { class: "drawer-section-title", "جزئیات سرنخ" }
                                button { class: "btn-icon", r#type: "button", aria_label: "بستن", onclick: move |_| selected_id.set(None), Icon { name: "x", size: 18 } }
                            }
                            div { class: "drawer-body",
                                if detail_loading() { Loading { label: "در حال بارگذاری جزئیات…" } }
                                else { EmptyState { title: "سرنخ پیدا نشد".to_string(), body: "ممکن است حذف شده باشد.".to_string(), icon: "leads" } }
                            }
                        },
                        Some(lead) => {
                            let id = str_of(&lead, "id").to_string();
                            let name = lead.get("contact_name").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("بدون نام").to_string();
                            let phone = str_of(&lead, "phone").to_string();
                            let stage = str_of(&lead, "stage").to_string();
                            let source = str_of(&lead, "source").to_string();
                            let tags: Vec<String> = lead.get("tags").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                            let value = lead.get("value_estimate").and_then(|v| v.as_i64());
                            let created_at = str_of(&lead, "created_at").to_string();
                            let updated_at = str_of(&lead, "updated_at").to_string();
                            let call_id = lead.get("call_id").and_then(|v| v.as_str()).map(str::to_string);
                            let appointment_id = lead.get("appointment_id").and_then(|v| v.as_str()).map(str::to_string);
                            rsx! {
                                div { class: "drawer-head",
                                    div { style: "min-width:0",
                                        div { class: "row-title", style: "font-size: 17px", "{name}" }
                                        div { class: "lead-card-phone", style: "margin-top: 4px",
                                            span { class: "mono", dir: "ltr", "{phone}" }
                                            span { class: "badge badge-{stage}", "{stage_label(&stage)}" }
                                        }
                                    }
                                    button {
                                        class: "btn-icon",
                                        r#type: "button",
                                        aria_label: "بستن جزئیات",
                                        onclick: move |_| selected_id.set(None),
                                        Icon { name: "x", size: 18 }
                                    }
                                }
                                div { class: "drawer-body",
                                    div { class: "detail-grid",
                                        div { class: "detail-cell",
                                            div { class: "detail-label", "منبع" }
                                            div { class: "detail-value", "{source_label(&source)}" }
                                        }
                                        div { class: "detail-cell",
                                            div { class: "detail-label", "ارزش تخمینی" }
                                            div { class: "detail-value", {value.map(fa_toman).unwrap_or_else(|| "—".to_string())} }
                                        }
                                        div { class: "detail-cell",
                                            div { class: "detail-label", "ساخته‌شده" }
                                            div { class: "detail-value", "{relative_time(&created_at)}" }
                                        }
                                        div { class: "detail-cell",
                                            div { class: "detail-label", "آخرین تغییر" }
                                            div { class: "detail-value", "{relative_time(&updated_at)}" }
                                        }
                                    }
                                    if !tags.is_empty() {
                                        div { class: "lead-card-tags",
                                            for tag in tags {
                                                span { key: "{tag}", class: "tag tag-soft", "{tag}" }
                                            }
                                        }
                                    }
                                    if call_id.is_some() || appointment_id.is_some() {
                                        div { class: "appt-card-sub",
                                            if let Some(cid) = call_id {
                                                span { class: "tag tag-voice", Icon { name: "phone", size: 12 } "تماس مرتبط: {truncate(&cid, 8)}" }
                                            }
                                            if let Some(aid) = appointment_id {
                                                span { class: "tag tag-staff", Icon { name: "calendar", size: 12 } "نوبت مرتبط: {truncate(&aid, 8)}" }
                                            }
                                        }
                                    }

                                    div {
                                        div { class: "drawer-section-title", "انتقال به مرحله" }
                                        div { class: "stage-buttons",
                                            for (st, label, _) in STAGES {
                                                {
                                                    let active = stage == st;
                                                    let lead_id_move = id.clone();
                                                    rsx! {
                                                        button {
                                                            key: "{st}",
                                                            r#type: "button",
                                                            class: if active { "filter-chip active" } else { "filter-chip" },
                                                            onclick: move |_| {
                                                                let lid = lead_id_move.clone();
                                                                spawn(async move {
                                                                    move_stage(ctx, leads, just_moved, announcement, lid, st).await;
                                                                    detail_version += 1;
                                                                });
                                                            },
                                                            "{label}"
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }

                                    div {
                                        div { class: "drawer-section-title", "ثبت یادداشت" }
                                        form {
                                            class: "form-stack",
                                            onsubmit: move |evt| {
                                                evt.prevent_default();
                                                if note_loading() { return; }
                                                let body_text = note_body.read().trim().to_string();
                                                if body_text.is_empty() {
                                                    let mut c = ctx;
                                                    c.toast(ToastKind::Warning, "متن یادداشت را وارد کنید.");
                                                    return;
                                                }
                                                let lead_id = id.clone();
                                                spawn(async move {
                                                    note_loading.set(true);
                                                    match api::post(ctx, &format!("/leads/{lead_id}/notes"), json!({ "body": body_text })).await {
                                                        Ok(_) => {
                                                            note_loading.set(false);
                                                            note_body.set(String::new());
                                                            let mut c = ctx;
                                                            c.toast(ToastKind::Success, "یادداشت ثبت شد");
                                                            detail_version += 1;
                                                        }
                                                        Err(e) => {
                                                            note_loading.set(false);
                                                            let mut c = ctx;
                                                            c.toast(ToastKind::Error, e.message);
                                                        }
                                                    }
                                                });
                                            },
                                            textarea {
                                                class: "input",
                                                placeholder: "مثلاً: مشتری ساعت ۱۰ صبح را ترجیح می‌دهد…",
                                                value: "{note_body}",
                                                oninput: move |e| note_body.set(e.value()),
                                            }
                                            button {
                                                class: "btn btn-primary btn-sm",
                                                r#type: "submit",
                                                disabled: note_loading(),
                                                Icon { name: "send", size: 14 }
                                                "ثبت یادداشت"
                                            }
                                        }
                                    }

                                    div {
                                        div { class: "drawer-section-title", "تایم‌لاین" }
                                        if detail_loading() {
                                            Loading { label: "در حال بارگذاری تایم‌لاین…" }
                                        } else if timeline.read().is_empty() {
                                            div { class: "muted", style: "font-size: 12.5px", "هنوز رویدادی ثبت نشده است." }
                                        } else {
                                            div { class: "timeline",
                                                for item in timeline.read().iter() {
                                                    {
                                                        let at = str_of(item, "at").to_string();
                                                        let kind = str_of(item, "kind").to_string();
                                                        let title = str_of(item, "title").to_string();
                                                        let ref_id = str_of(item, "ref_id").to_string();
                                                        rsx! {
                                                            div { key: "{ref_id}-{at}-{kind}", class: "timeline-item",
                                                                div { class: "timeline-icon kind-{kind}", Icon { name: timeline_icon(&kind), size: 14 } }
                                                                div { class: "timeline-content",
                                                                    div { class: "timeline-title", "{title}" }
                                                                    div { class: "timeline-time", "{relative_time(&at)}" }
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
                }
            }
        }
    }
}

#[component]
fn LeadCard(
    lead: Value,
    leads_signal: Signal<Vec<Value>>,
    #[props(default = false)] flash: bool,
    on_open: EventHandler<String>,
    drag_lead: Signal<Option<String>>,
    on_move: EventHandler<(String, &'static str)>,
) -> Element {
    let id = str_of(&lead, "id").to_string();
    let name = lead
        .get("contact_name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("بدون نام")
        .to_string();
    let phone = str_of(&lead, "phone").to_string();
    let source = str_of(&lead, "source").to_string();
    let stage = str_of(&lead, "stage").to_string();
    let tags: Vec<String> = lead
        .get("tags")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let value = lead.get("value_estimate").and_then(|v| v.as_i64());
    let created_at = str_of(&lead, "created_at").to_string();
    let idx = stage_index(&stage);
    let prev_stage: Option<&'static str> = if idx > 0 {
        Some(STAGES[idx - 1].0)
    } else {
        None
    };
    let next_stage: Option<&'static str> = if idx + 1 < STAGES.len() {
        Some(STAGES[idx + 1].0)
    } else {
        None
    };
    let _ = leads_signal;
    let dragging = drag_lead.read().as_deref() == Some(id.as_str());

    let id_keydown = id.clone();
    let id_drag = id.clone();
    let id_open = id.clone();
    let id_prev = id.clone();
    let id_next = id.clone();

    let card_class = match (dragging, flash) {
        (true, _) => "lead-card dragging",
        (false, true) => "lead-card drop-flash",
        (false, false) => "lead-card",
    };

    rsx! {
        div {
            key: "{id}",
            class: "{card_class}",
            tabindex: "0",
            role: "button",
            aria_label: format!("سرنخ {} — مرحله {}", name, stage_label(&stage)),
            draggable: "true",
            ondragstart: move |_| drag_lead.set(Some(id_drag.clone())),
            ondragend: move |_| drag_lead.set(None),
            onclick: move |_| on_open.call(id_open.clone()),
            onkeydown: move |e| {
                if e.modifiers().ctrl() {
                    match e.key() {
                        Key::ArrowLeft => {
                            if let Some(target) = next_stage {
                                e.prevent_default();
                                on_move.call((id_keydown.clone(), target));
                            }
                        }
                        Key::ArrowRight => {
                            if let Some(target) = prev_stage {
                                e.prevent_default();
                                on_move.call((id_keydown.clone(), target));
                            }
                        }
                        _ => {}
                    }
                } else if e.key() == Key::Enter || e.key() == Key::Character(" ".into()) {
                    e.prevent_default();
                    on_open.call(id_keydown.clone());
                }
            },
            div { class: "lead-card-top",
                div { class: "lead-card-name", "{name}" }
                span { class: "badge badge-source-{source}", "{source_label(&source)}" }
            }
            div { class: "lead-card-phone",
                Icon { name: "phone", size: 12 }
                span { class: "mono", dir: "ltr", "{phone}" }
            }
            if !tags.is_empty() {
                div { class: "lead-card-tags",
                    for tag in tags.iter().take(3) {
                        span { key: "{tag}", class: "tag tag-soft", "{tag}" }
                    }
                }
            }
            div { class: "lead-card-foot",
                span { "{relative_time(&created_at)}" }
                div { class: "lead-card-move",
                    if let Some(prev) = prev_stage {
                        button {
                            class: "btn-icon",
                            r#type: "button",
                            aria_label: format!("انتقال به {}", stage_label(prev)),
                            title: format!("انتقال به {}", stage_label(prev)),
                            onclick: move |e| {
                                e.stop_propagation();
                                on_move.call((id_prev.clone(), prev));
                            },
                            Icon { name: "chevron-right", size: 14 }
                        }
                    }
                    if let Some(next) = next_stage {
                        button {
                            class: "btn-icon",
                            r#type: "button",
                            aria_label: format!("انتقال به {}", stage_label(next)),
                            title: format!("انتقال به {}", stage_label(next)),
                            onclick: move |e| {
                                e.stop_propagation();
                                on_move.call((id_next.clone(), next));
                            },
                            Icon { name: "chevron-left", size: 14 }
                        }
                    }
                }
            }
            if let Some(v) = value {
                div { class: "lead-card-foot",
                    span { class: "lead-card-value", "{fa_toman(v)}" }
                }
            }
        }
    }
}
