//! Authenticated application shell: sidebar, topbar, command palette, live events.

use dioxus::prelude::*;
use serde_json::Value;
use uuid::Uuid;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::KeyboardEvent;

use crate::api;
use crate::components::{EmptyState, Loading, Modal};
use crate::format::{event_label, fa, initials, relative_time, role_label, urlencode};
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

    // Global Ctrl+K / Cmd+K shortcut.
    use_hook(move || {
        let window = web_sys::window().unwrap();
        let cb = Closure::<dyn FnMut(KeyboardEvent)>::new(move |e: KeyboardEvent| {
            if (e.ctrl_key() || e.meta_key()) && e.key().eq_ignore_ascii_case("k") {
                e.prevent_default();
                let current = *ctx.palette_open.read();
                ctx.palette_open.set(!current);
            }
        });
        let _ = window.add_event_listener_with_callback("keydown", cb.as_ref().unchecked_ref());
        cb.forget();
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
            aside { class: "sidebar glass",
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
                    span { class: "mono", dir: "ltr", "{tenant.as_ref().map(|t| t.slug.clone()).unwrap_or_default()}" }
                }
                nav { class: "nav-list", aria_label: "منوی اصلی",
                    for item in nav_items() {
                        Link {
                            key: "{item.label}",
                            to: item.route.clone(),
                            class: if route == item.route { "nav-item active" } else { "nav-item" },
                            span { class: "nav-icon", Icon { name: item.icon, size: 19 } }
                            span { class: "nav-label", "{item.label}" }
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
                        title: "خروج",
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
                                div { class: "notif-panel glass",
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

#[component]
fn CommandPalette() -> Element {
    let mut ctx = use_context::<AppCtx>();
    let nav = use_navigator();
    let mut query = use_signal(String::new);
    let mut results = use_signal(Vec::<Value>::new);
    let mut searching = use_signal(|| false);
    let mut search_error = use_signal(|| Option::<String>::None);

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

    rsx! {
        Modal {
            title: "جستجوی سریع",
            on_close: move |_| ctx.palette_open.set(false),
            div { class: "palette",
                div { class: "palette-input-wrap",
                    span { class: "palette-search-icon", Icon { name: "search", size: 18 } }
                    input {
                        id: "palette-input",
                        class: "input palette-input",
                        r#type: "text",
                        placeholder: "نام سرنخ، شماره موبایل یا نام صفحه…",
                        value: "{q}",
                        oninput: move |e| {
                            let value = e.value();
                            query.set(value.clone());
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
                            if e.key() == Key::Escape {
                                ctx.palette_open.set(false);
                            }
                        },
                    }
                }
                div { class: "palette-section-title", "صفحه‌ها" }
                div { class: "palette-pages",
                    for (label, icon, route) in pages {
                        button {
                            key: "{label}",
                            class: "palette-item",
                            r#type: "button",
                            onclick: move |_| {
                                let target = route.clone();
                                ctx.palette_open.set(false);
                                nav.push(target);
                            },
                            span { class: "palette-item-icon", Icon { name: icon, size: 17 } }
                            span { "{label}" }
                        }
                    }
                }
                div { class: "palette-section-title", "سرنخ‌ها" }
                if searching() {
                    Loading { label: "در حال جستجو…" }
                } else if let Some(err) = search_error.read().as_ref() {
                    div { class: "field-error", "{err}" }
                } else if q.trim().chars().count() >= 2 && results.read().is_empty() {
                    EmptyState {
                        title: format!("نتیجه‌ای برای «{}» پیدا نشد", q.trim()),
                        body: "عبارت دیگری را امتحان کنید یا از صفحه سرنخ‌ها جستجو کنید.".to_string(),
                        icon: "search",
                    }
                } else {
                    for lead in results.read().iter() {
                        {
                            let id = lead.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                            let name = lead
                                .get("contact_name")
                                .and_then(|v| v.as_str())
                                .map(str::to_string)
                                .unwrap_or_else(|| "بدون نام".to_string());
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
                            let lead_uuid = Uuid::parse_str(&id).ok();
                            rsx! {
                                button {
                                    key: "{id}",
                                    class: "palette-item",
                                    r#type: "button",
                                    onclick: move |_| {
                                        ctx.focus_lead.set(lead_uuid);
                                        ctx.palette_open.set(false);
                                        nav.push(Route::Leads {});
                                    },
                                    span { class: "palette-item-icon", Icon { name: "leads", size: 17 } }
                                    span { class: "palette-item-main", "{name}" }
                                    span { class: "mono muted", dir: "ltr", "{phone}" }
                                    span { class: "badge badge-stage-{stage}", "{crate::format::stage_label(&stage)}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
