//! Authenticated application shell: sidebar, topbar, command palette, live events.

use dioxus::prelude::*;
use serde_json::Value;
use uuid::Uuid;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::KeyboardEvent;

use crate::api;
use crate::components::{Loading, Modal};
use crate::format::{event_label, fa, initials, relative_time, role_label, stage_label, urlencode};
use crate::icons::Icon;
use crate::pages::{sse, Route};
use crate::state::AppCtx;

#[derive(Clone)]
struct NavItem {
    route: Route,
    label: &'static str,
    icon: &'static str,
}

fn nav_items() -> Vec<NavItem> {
    vec![
        NavItem {
            route: Route::Dashboard {},
            label: "داشبورد",
            icon: "dashboard",
        },
        NavItem {
            route: Route::Leads {},
            label: "سرنخ‌ها",
            icon: "leads",
        },
        NavItem {
            route: Route::Calendar {},
            label: "تقویم",
            icon: "calendar",
        },
        NavItem {
            route: Route::Settings {},
            label: "تنظیمات",
            icon: "settings",
        },
    ]
}

fn vertical_label(v: &str) -> &'static str {
    match v {
        "clinic" => "کلینیک",
        "real_estate" => "املاک",
        "hotel" => "هتل",
        _ => "کسب‌وکار",
    }
}

fn page_title(route: &Route) -> &'static str {
    match route {
        Route::Dashboard {} => "داشبورد",
        Route::Leads {} => "سرنخ‌ها",
        Route::Calendar {} => "تقویم",
        Route::Settings {} => "تنظیمات",
        Route::Login {} => "ورود",
        Route::Identity { .. } => "تکمیل هویت نوبت",
        _ => "صفحه پیدا نشد",
    }
}

#[component]
pub fn Shell() -> Element {
    let mut ctx = use_context::<AppCtx>();
    let nav = use_navigator();
    let route = use_route::<Route>();
    let mut notifications_open = use_signal(|| false);

    let initialized = ctx.session.read().initialized;
    let user = ctx.user();

    // Redirect to login when not authenticated.
    use_effect(move || {
        let session = ctx.session.read();
        if session.initialized && session.user.is_none() {
            drop(session);
            sse::disconnect();
            nav.replace(Route::Login {});
        }
    });

    // Keep the document title in sync with the current page.
    let title = page_title(&route);
    use_effect(use_reactive((&title,), move |(title,)| {
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            doc.set_title(&format!("{title} | Null CRM"));
        }
    }));

    // Tenant accent theme (clinic = blue, real_estate = violet).
    let vertical = ctx
        .tenant()
        .map(|t| t.vertical)
        .unwrap_or_else(|| "clinic".to_string());
    use_effect(move || {
        if let Some(root) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.document_element())
        {
            let _ = root.set_attribute("data-vertical", &vertical);
        }
    });

    // Live events subscription (re-runs when the access token is renewed).
    let token = ctx.token();
    use_effect(use_reactive((&token,), move |(token,)| {
        if let Some(t) = token {
            sse::connect(ctx, &t);
        }
    }));

    // Renew the 15-minute access token every 12 minutes (also refreshes the SSE token).
    use_hook(move || {
        spawn(async move {
            loop {
                gloo_timers::future::TimeoutFuture::new(12 * 60 * 1000).await;
                if ctx.token().is_some() {
                    let _ = api::try_refresh(ctx).await;
                }
            }
        });
    });

    // Global Ctrl+K / Cmd+K shortcut (matches the cmdk convention: e.key === 'k' && (metaKey || ctrlKey)).
    // The listener is removed automatically when the shell unmounts, so login/logout cycles
    // never leave duplicate listeners behind.
    use_hook(move || {
        let window = web_sys::window().unwrap();
        let cb = Closure::<dyn FnMut(KeyboardEvent)>::new(move |e: KeyboardEvent| {
            if (e.ctrl_key() || e.meta_key()) && e.key().eq_ignore_ascii_case("k") {
                e.prevent_default();
                let current = *ctx.palette_open.read();
                ctx.palette_open.set(!current);
            }
        });
        crate::components::WindowKeyListener::new(window, cb)
    });

    let palette_open = *ctx.palette_open.read();

    if !initialized || user.is_none() {
        return rsx! {
            div { class: "app-loading", Loading { label: "در حال آماده‌سازی…" } }
        };
    }
    let user = user.expect("checked above");
    let tenant = ctx.tenant();
    let tenant_name = tenant
        .as_ref()
        .map(|t| t.name.clone())
        .unwrap_or_else(|| "Null CRM".to_string());
    let tenant_vertical = tenant
        .as_ref()
        .map(|t| vertical_label(&t.vertical).to_string())
        .unwrap_or_default();
    let tenant_slug = tenant.as_ref().map(|t| t.slug.clone()).unwrap_or_default();
    let event_count = ctx.events.read().len();
    let do_logout: Callback<()> = Callback::new(move |_| {
        spawn(async move {
            api::logout(ctx).await;
            sse::disconnect();
            nav.replace(Route::Login {});
        });
    });

    rsx! {
        div { class: "app-shell",
            aside { class: "sidebar glass", aria_label: "ناوبری اصلی",
                div { class: "sidebar-brand",
                    div { class: "brand-mark", Icon { name: "logo", size: 22 } }
                    div { class: "brand-text",
                        div { class: "brand-name-sm", "Null CRM" }
                        div { class: "brand-sub", "{tenant_name}" }
                    }
                }
                div { class: "tenant-pill",
                    span { class: "tenant-dot" }
                    span { "{tenant_vertical}" }
                    span { class: "muted", "·" }
                    span { class: "mono", dir: "ltr", "{tenant_slug}" }
                }
                nav { class: "nav-list", aria_label: "منوی اصلی",
                    for item in nav_items() {
                        {
                            let is_active = route == item.route;
                            rsx! {
                                Link {
                                    key: "{item.label}",
                                    to: item.route.clone(),
                                    class: if is_active { "nav-item active" } else { "nav-item" },
                                    aria_current: if is_active { "page" } else { "false" },
                                    span { class: "nav-icon", Icon { name: item.icon, size: 20 } }
                                    span { class: "nav-label", "{item.label}" }
                                }
                            }
                        }
                    }
                }
                div { class: "sidebar-spacer" }
                div { class: "sidebar-user",
                    div { class: "avatar", "{initials(&user.full_name)}" }
                    div { class: "sidebar-user-text",
                        div { class: "sidebar-user-name", "{user.full_name}" }
                        div { class: "sidebar-user-role", "{role_label(user.role.as_str())}" }
                    }
                    button {
                        class: "btn-icon",
                        r#type: "button",
                        aria_label: "خروج از حساب",
                        title: "خروج از حساب",
                        onclick: move |_| do_logout.call(()),
                        Icon { name: "logout", size: 18 }
                    }
                }
            }
            div { class: "main-col",
                header { class: "topbar glass",
                    button {
                        class: "search-trigger",
                        r#type: "button",
                        aria_label: "جستجوی سریع",
                        onclick: move |_| ctx.palette_open.set(true),
                        Icon { name: "search", size: 17 }
                        span { class: "search-trigger-text", "جستجوی سرنخ، نوبت یا صفحه…" }
                        kbd { dir: "ltr", "Ctrl K" }
                    }
                    div { class: "topbar-tenant",
                        span { class: "tenant-dot" }
                        span { "{tenant_name}" }
                    }
                    div { class: "topbar-actions",
                        div { class: "notif-wrap",
                            button {
                                class: "btn-icon notif-btn",
                                r#type: "button",
                                aria_label: "رویدادهای زنده",
                                aria_expanded: if notifications_open() { "true" } else { "false" },
                                onclick: move |_| {
                                    let cur = *notifications_open.peek();
                                    notifications_open.set(!cur);
                                },
                                Icon { name: "bell", size: 19 }
                                if event_count > 0 {
                                    span { class: "notif-count", "{fa(&event_count.min(99).to_string())}" }
                                }
                            }
                            if notifications_open() {
                                div { class: "notif-panel glass", role: "status", aria_live: "polite",
                                    div { class: "notif-head", "رویدادهای زنده" }
                                    if ctx.events.read().is_empty() {
                                        div { class: "notif-empty", "هنوز رویدادی نرسیده است." }
                                    } else {
                                        for ev in ctx.events.read().iter().take(10) {
                                            div { key: "{ev.id}", class: "notif-item",
                                                span { class: "notif-dot" }
                                                div {
                                                    div { class: "notif-title", "{event_label(&ev.event)}" }
                                                    div { class: "notif-time", "{relative_time(&ev.at)}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        button {
                            class: "btn-icon mobile-only",
                            r#type: "button",
                            aria_label: "خروج از حساب",
                            onclick: move |_| do_logout.call(()),
                            Icon { name: "logout", size: 18 }
                        }
                        div { class: "topbar-user",
                            div { class: "avatar avatar-sm", "{initials(&user.full_name)}" }
                            div { class: "topbar-user-name", "{user.full_name}" }
                        }
                    }
                }
                main { class: "content",
                    Outlet::<Route> {}
                }
            }
        }
        if palette_open {
            CommandPalette {}
        }
    }
}

#[derive(Clone, PartialEq)]
enum PaletteAction {
    Page(Route),
    Lead(Uuid),
}

/// Command palette — accessible combobox + listbox (WAI-ARIA APG combobox pattern):
/// ↑/↓ move the active option, Enter opens it, Escape closes the palette,
/// DOM focus stays on the input while `aria-activedescendant` points at the active option.
#[component]
fn CommandPalette() -> Element {
    let mut ctx = use_context::<AppCtx>();
    let nav = use_navigator();
    let mut query = use_signal(String::new);
    let mut results = use_signal(Vec::<Value>::new);
    let mut searching = use_signal(|| false);
    let mut search_error = use_signal(|| Option::<String>::None);
    let mut active_index = use_signal(|| 0usize);

    // Focus the input when the palette opens.
    use_effect(move || {
        spawn(async move {
            gloo_timers::future::TimeoutFuture::new(30).await;
            if let Some(input) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id("palette-input"))
            {
                if let Some(input) = input.dyn_ref::<web_sys::HtmlInputElement>() {
                    let _ = input.focus();
                }
            }
        });
    });

    let pages: Vec<(&'static str, &'static str, Route)> = vec![
        ("داشبورد", "dashboard", Route::Dashboard {}),
        ("سرنخ‌ها", "leads", Route::Leads {}),
        ("تقویم", "calendar", Route::Calendar {}),
        ("تنظیمات", "settings", Route::Settings {}),
    ];
    let q = query.read().clone();
    let lead_results = results.read().clone();

    // Combined, ordered list of actions for keyboard navigation: pages first, then leads.
    let mut actions: Vec<PaletteAction> = pages
        .iter()
        .map(|(_, _, route)| PaletteAction::Page(route.clone()))
        .collect();
    for lead in &lead_results {
        if let Some(id) = lead
            .get("id")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
        {
            actions.push(PaletteAction::Lead(id));
        }
    }
    let actions_len = actions.len();
    let active = if actions_len == 0 {
        0
    } else {
        (*active_index.read()).min(actions_len - 1)
    };
    let active_id = if actions_len > 0 {
        format!("palette-item-{active}")
    } else {
        String::new()
    };

    let activate: Callback<PaletteAction> = Callback::new(move |action: PaletteAction| {
        let mut ctx = ctx;
        ctx.palette_open.set(false);
        match action {
            PaletteAction::Page(route) => {
                nav.push(route);
            }
            PaletteAction::Lead(id) => {
                ctx.focus_lead.set(Some(id));
                nav.push(Route::Leads {});
            }
        }
    });

    let actions_for_keys = actions.clone();

    rsx! {
        Modal {
            title: "جستجوی سریع",
            on_close: move |_| ctx.palette_open.set(false),
            div {
                id: "palette-listbox",
                class: "palette",
                role: "listbox",
                aria_label: "نتایج جستجو",
                div { class: "palette-input-wrap",
                    span { class: "palette-search-icon", Icon { name: "search", size: 18 } }
                    input {
                        id: "palette-input",
                        class: "input palette-input",
                        r#type: "text",
                        role: "combobox",
                        aria_label: "جستجوی سریع",
                        aria_expanded: "true",
                        aria_controls: "palette-listbox",
                        aria_autocomplete: "list",
                        aria_activedescendant: "{active_id}",
                        placeholder: "نام سرنخ، شماره موبایل یا نام صفحه…",
                        autocomplete: "off",
                        value: "{q}",
                        oninput: move |e| {
                            let value = e.value();
                            query.set(value.clone());
                            active_index.set(0);
                            search_error.set(None);
                            let trimmed = value.trim().to_string();
                            if trimmed.chars().count() < 2 {
                                results.set(vec![]);
                                searching.set(false);
                                return;
                            }
                            searching.set(true);
                            spawn(async move {
                                gloo_timers::future::TimeoutFuture::new(250).await;
                                if query.read().trim() != trimmed {
                                    return;
                                }
                                let path = format!("/leads?q={}&limit=5", urlencode(&trimmed));
                                match api::get(ctx, &path).await {
                                    Ok(body) => {
                                        let items = body
                                            .get("data")
                                            .and_then(|d| d.as_array())
                                            .cloned()
                                            .unwrap_or_default();
                                        results.set(items);
                                    }
                                    Err(err) => {
                                        search_error.set(Some(err.message));
                                    }
                                }
                                searching.set(false);
                            });
                        },
                        onkeydown: move |e| {
                            match e.key() {
                                Key::Escape => {
                                    ctx.palette_open.set(false);
                                }
                                Key::ArrowDown => {
                                    e.prevent_default();
                                    if actions_len > 0 {
                                        active_index.set((active + 1) % actions_len);
                                    }
                                }
                                Key::ArrowUp => {
                                    e.prevent_default();
                                    if actions_len > 0 {
                                        active_index.set((active + actions_len - 1) % actions_len);
                                    }
                                }
                                Key::Enter => {
                                    e.prevent_default();
                                    if let Some(action) = actions_for_keys.get(active).cloned() {
                                        activate.call(action);
                                    }
                                }
                                _ => {}
                            }
                        },
                    }
                }
                div { class: "palette-section-title", "صفحه‌ها" }
                div { class: "palette-pages",
                    for (idx, (label, icon, route)) in pages.iter().enumerate() {
                        {
                            let action = PaletteAction::Page(route.clone());
                            let is_active = active == idx;
                            rsx! {
                                button {
                                    key: "{label}",
                                    id: "palette-item-{idx}",
                                    class: if is_active { "palette-item selected" } else { "palette-item" },
                                    r#type: "button",
                                    role: "option",
                                    aria_selected: if is_active { "true" } else { "false" },
                                    onmouseenter: move |_| active_index.set(idx),
                                    onclick: move |_| activate.call(action.clone()),
                                    span { class: "palette-item-icon", Icon { name: icon, size: 17 } }
                                    span { "{label}" }
                                }
                            }
                        }
                    }
                }
                div { class: "palette-section-title", "سرنخ‌ها" }
                if q.trim().chars().count() < 2 {
                    div { class: "palette-empty", "برای جستجوی سرنخ، حداقل ۲ کاراکتر بنویسید." }
                } else if searching() {
                    Loading { label: "در حال جستجو…" }
                } else if let Some(err) = search_error.read().as_ref() {
                    div { class: "field-error", "{err}" }
                } else if lead_results.is_empty() {
                    div { class: "palette-empty", "نتیجه‌ای برای «{q.trim()}» پیدا نشد." }
                } else {
                    for (i, lead) in lead_results.iter().enumerate() {
                        {
                            let index = pages.len() + i;
                            let id = lead.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                            let name = lead
                                .get("contact_name")
                                .and_then(|v| v.as_str())
                                .filter(|s| !s.is_empty())
                                .unwrap_or("بدون نام")
                                .to_string();
                            let phone = lead
                                .get("phone")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            let stage = lead
                                .get("stage")
                                .and_then(|v| v.as_str())
                                .unwrap_or("new")
                                .to_string();
                            let lead_uuid = Uuid::parse_str(&id).unwrap_or_default();
                            let action = PaletteAction::Lead(lead_uuid);
                            let is_active = active == index;
                            rsx! {
                                button {
                                    key: "{id}",
                                    id: "palette-item-{index}",
                                    class: if is_active { "palette-item selected" } else { "palette-item" },
                                    r#type: "button",
                                    role: "option",
                                    aria_selected: if is_active { "true" } else { "false" },
                                    onmouseenter: move |_| active_index.set(index),
                                    onclick: move |_| activate.call(action.clone()),
                                    span { class: "palette-item-icon", Icon { name: "leads", size: 17 } }
                                    span { class: "palette-item-main", "{name}" }
                                    span { class: "mono muted", dir: "ltr", "{phone}" }
                                    span { class: "badge badge-stage-{stage}", "{stage_label(&stage)}" }
                                }
                            }
                        }
                    }
                }
                div { class: "palette-foot",
                    span { kbd { "↑" } kbd { "↓" } " جابه‌جایی" }
                    span { kbd { "Enter" } " باز کردن" }
                    span { kbd { "Esc" } " بستن" }
                }
            }
        }
    }
}
