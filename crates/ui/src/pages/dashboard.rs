//! Dashboard: 4 KPI cards, today's appointments, live call feed and top intents.

use dioxus::prelude::*;
use serde_json::Value;

use crate::api;
use crate::components::{CountUp, EmptyState, ErrorBanner, Loading, StatCard};
use crate::format::{
    appointment_status_label, call_outcome_label, fa, fa_number, fa_percent, jalali_full_date,
    relative_time, tehran_today, time_hhmm,
};
use crate::icons::Icon;
use crate::pages::Route;
use crate::state::AppCtx;

fn name_by_id(list: &[Value], id: &str) -> String {
    list.iter()
        .find(|item| item.get("id").and_then(|v| v.as_str()) == Some(id))
        .and_then(|item| item.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("—")
        .to_string()
}

#[component]
pub fn Dashboard() -> Element {
    let ctx = use_context::<AppCtx>();
    let nav = use_navigator();
    let mut range = use_signal(|| "today".to_string());
    let mut stats = use_signal(|| Option::<Value>::None);
    let mut stats_error = use_signal(|| Option::<String>::None);
    let mut load_error = use_signal(|| Option::<String>::None);
    let mut loading = use_signal(|| true);
    let mut appointments = use_signal(Vec::<Value>::new);
    let mut calls = use_signal(Vec::<Value>::new);
    let mut services = use_signal(Vec::<Value>::new);
    let mut resources = use_signal(Vec::<Value>::new);

    use_effect(move || {
        let current_range = range.read().clone();
        let _ = ctx.data_version.read(); // refetch whenever the server pushes an event
        spawn(async move {
            loading.set(true);
            stats_error.set(None);
            load_error.set(None);
            let today = tehran_today().format("%Y-%m-%d").to_string();

            match api::get(ctx, &format!("/stats/overview?range={current_range}")).await {
                Ok(v) => stats.set(Some(v)),
                Err(e) => stats_error.set(Some(e.message)),
            }

            let appts_res = api::get(
                ctx,
                &format!("/appointments?date_from={today}&date_to={today}&limit=100"),
            )
            .await;
            let calls_res = api::get(ctx, "/calls?limit=8").await;
            let services_res = api::get(ctx, "/services").await;
            let resources_res = api::get(ctx, "/resources").await;

            match (appts_res, calls_res, services_res, resources_res) {
                (Ok(a), Ok(c), Ok(s), Ok(r)) => {
                    appointments.set(a["data"].as_array().cloned().unwrap_or_default());
                    calls.set(c["data"].as_array().cloned().unwrap_or_default());
                    services.set(s.as_array().cloned().unwrap_or_default());
                    resources.set(r.as_array().cloned().unwrap_or_default());
                }
                (Err(e), _, _, _) | (_, Err(e), _, _) | (_, _, Err(e), _) | (_, _, _, Err(e)) => {
                    load_error.set(Some(e.message));
                }
            }
            loading.set(false);
        });
    });

    let user = ctx.user();
    let today_label = jalali_full_date(tehran_today());
    let stats_val = stats.read().clone().unwrap_or(Value::Null);
    let calls_total = stats_val
        .get("calls_total")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let calls_missed = stats_val
        .get("calls_missed")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let appts_created = stats_val
        .get("appointments_created")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let appts_confirmed = stats_val
        .get("appointments_confirmed")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let leads_new = stats_val
        .get("leads_new")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let conversion = stats_val
        .get("conversion_rate")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let no_show = stats_val
        .get("no_show_rate")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);

    let top_intents: Vec<(String, i64)> = stats_val
        .get("top_intents")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|i| {
                    (
                        i.get("intent")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        i.get("count").and_then(|v| v.as_i64()).unwrap_or(0),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let max_intent = top_intents
        .iter()
        .map(|(_, c)| *c)
        .max()
        .unwrap_or(1)
        .max(1);

    let range_label: &str = match range.read().as_str() {
        "7d" => "۷ روز گذشته",
        "30d" => "۳۰ روز گذشته",
        _ => "امروز",
    };
    let greeting = user
        .as_ref()
        .map(|u| format!("سلام، {}", u.full_name))
        .unwrap_or_else(|| "سلام".to_string());

    rsx! {
        div { class: "page",
            div { class: "page-head",
                div {
                    h1 { class: "page-title", "{greeting}" }
                    p { class: "page-sub", "{today_label} — نمای کلی تماس‌ها، نوبت‌ها و سرنخ‌ها" }
                }
                div { class: "segmented", role: "tablist", aria_label: "بازه زمانی",
                    for (value, label) in [("today", "امروز"), ("7d", "۷ روز"), ("30d", "۳۰ روز")] {
                        button {
                            key: "{value}",
                            r#type: "button",
                            class: if range.read().as_str() == value { "segmented-item active" } else { "segmented-item" },
                            role: "tab",
                            aria_selected: if range.read().as_str() == value { "true" } else { "false" },
                            onclick: move |_| range.set(value.to_string()),
                            "{label}"
                        }
                    }
                }
            }

            if let Some(err) = stats_error.read().as_ref() {
                ErrorBanner { message: format!("آمار بارگذاری نشد: {err}") }
            }

            div { class: "stat-grid",
                StatCard {
                    title: format!("تماس‌ها · {range_label}"),
                    value: rsx! { CountUp { target: calls_total as f64 } },
                    sub: format!("بی‌پاسخ: {}", fa_number(calls_missed)),
                    accent: "brand",
                    icon: "phone",
                }
                StatCard {
                    title: "نوبت‌های ساخته‌شده",
                    value: rsx! { CountUp { target: appts_created as f64 } },
                    sub: format!("تأییدشده: {}", fa_number(appts_confirmed)),
                    accent: "violet",
                    icon: "calendar",
                }
                StatCard {
                    title: "سرنخ‌های جدید",
                    value: rsx! { CountUp { target: leads_new as f64 } },
                    sub: format!("نرخ عدم حضور: {}", fa_percent(no_show)),
                    accent: "cyan",
                    icon: "leads",
                }
                div { class: "stat-card glass stat-success",
                    div { class: "stat-head",
                        span { class: "stat-icon", Icon { name: "sparkles", size: 20 } }
                        span { class: "stat-title", "نرخ تبدیل" }
                    }
                    div { class: "stat-value",
                        CountUp { target: conversion, percent: true }
                    }
                    div { class: "stat-sub", "سهم تماس‌های منجر به اقدام ثبت‌شده" }
                }
            }

            if loading() {
                Loading { label: "در حال به‌روزرسانی داشبورد…" }
            }

            if let Some(err) = load_error.read().as_ref() {
                ErrorBanner { message: err.clone() }
            }

            div { class: "dash-grid",
                section { class: "panel glass", aria_label: "نوبت‌های امروز",
                    div { class: "panel-head",
                        div { class: "panel-title",
                            Icon { name: "calendar", size: 18 }
                            span { "نوبت‌های امروز" }
                        }
                        button {
                            class: "btn btn-ghost btn-sm",
                            r#type: "button",
                            onclick: move |_| { nav.push(Route::Calendar {}); },
                            "تقویم کامل"
                        }
                    }
                    if appointments.read().is_empty() {
                        EmptyState {
                            title: "امروز نوبتی ثبت نشده است".to_string(),
                            body: "نوبت‌های تلفنی و حضوری امروز اینجا نمایش داده می‌شوند.".to_string(),
                            icon: "calendar",
                            action_label: "رزرو نوبت جدید".to_string(),
                            on_action: Some(EventHandler::new(move |_| { nav.push(Route::Calendar {}); })),
                        }
                    } else {
                        div { class: "list-stack",
                            for appt in appointments.read().iter() {
                                {
                                    let id = appt["id"].as_str().unwrap_or("").to_string();
                                    let start = appt["start_at"].as_str().unwrap_or("").to_string();
                                    let end = appt["end_at"].as_str().unwrap_or("").to_string();
                                    let status = appt["status"].as_str().unwrap_or("").to_string();
                                    let source = appt["source"].as_str().unwrap_or("").to_string();
                                    let first_name = appt["customer_first_name"].as_str().unwrap_or("مهمان").to_string();
                                    let source_label_text = if source == "voice_agent" { "دستیار صوتی" } else { "پذیرش" };
                                    let service_name = name_by_id(&services.read(), appt["service_id"].as_str().unwrap_or(""));
                                    let resource_name = name_by_id(&resources.read(), appt["resource_id"].as_str().unwrap_or(""));
                                    rsx! {
                                        div { key: "{id}", class: "row-item appt-row",
                                            div { class: "appt-time mono", dir: "ltr",
                                                span { "{time_hhmm(&start)}" }
                                                span { class: "appt-time-sep", "–" }
                                                span { "{time_hhmm(&end)}" }
                                            }
                                            div { class: "row-main",
                                                div { class: "row-title", "{service_name}" }
                                                div { class: "row-sub", "{first_name} · {resource_name}" }
                                            }
                                            span { class: if source == "voice_agent" { "tag tag-voice" } else { "tag tag-staff" },
                                                Icon { name: "phone", size: 13 }
                                                "{source_label_text}"
                                            }
                                            span { class: "badge badge-{status}", "{appointment_status_label(&status)}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                section { class: "panel glass", aria_label: "تماس‌های اخیر",
                    div { class: "panel-head",
                        div { class: "panel-title",
                            Icon { name: "phone", size: 18 }
                            span { "تماس‌های اخیر" }
                        }
                        span { class: "panel-hint live-hint",
                            span { class: "live-dot" }
                            span { "به‌روزرسانی زنده" }
                        }
                    }
                    if calls.read().is_empty() {
                        EmptyState {
                            title: "هنوز تماسی ثبت نشده است".to_string(),
                            body: "به محض ثبت تماس توسط دستیار صوتی، کارت آن با انیمیشن اینجا ظاهر می‌شود.".to_string(),
                            icon: "phone",
                        }
                    } else {
                        div { class: "feed-list",
                            for call in calls.read().iter() {
                                {
                                    let id = call["id"].as_str().unwrap_or("").to_string();
                                    let outcome = call["outcome"].as_str().unwrap_or("other").to_string();
                                    let intent = call["intent"].as_str().unwrap_or("").to_string();
                                    let summary = call["summary"].as_str().unwrap_or("").to_string();
                                    let at = call["started_at"].as_str().unwrap_or("").to_string();
                                    let duration = call["duration_sec"].as_i64().unwrap_or(0);
                                    rsx! {
                                        div { key: "{id}", class: "feed-card",
                                            div { class: "feed-head",
                                                span { class: "badge badge-outcome-{outcome}",
                                                    Icon { name: "phone", size: 12 }
                                                    "{call_outcome_label(&outcome)}"
                                                }
                                                span { class: "feed-time", "{relative_time(&at)}" }
                                            }
                                            if !intent.is_empty() {
                                                div { class: "feed-intent", "{intent}" }
                                            }
                                            if !summary.is_empty() {
                                                div { class: "feed-summary", "{summary}" }
                                            }
                                            div { class: "feed-meta",
                                                span { Icon { name: "clock", size: 12 } "{fa(&duration.to_string())} ثانیه" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if !top_intents.is_empty() {
                        div { class: "intents",
                            div { class: "panel-subtitle", "پرتکرارترین نیت تماس‌ها" }
                            for (intent, count) in top_intents {
                                div { key: "{intent}", class: "intent-row",
                                    span { class: "intent-name", "{intent}" }
                                    div { class: "intent-bar-wrap",
                                        div {
                                            class: "intent-bar",
                                            style: "width: {((count as f64 / max_intent as f64) * 100.0).round()}%",
                                        }
                                    }
                                    span { class: "intent-count mono", "{fa(&count.to_string())}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
