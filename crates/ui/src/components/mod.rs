//! Shared UI components (Aurora design system).

use dioxus::prelude::*;

use crate::format::{fa_number_f64, fa_percent};
use crate::icons::Icon;
use crate::state::AppCtx;

#[component]
pub fn Modal(
    title: String,
    on_close: EventHandler<()>,
    children: Element,
    #[props(default = false)] wide: bool,
) -> Element {
    rsx! {
        div {
            class: "modal-backdrop",
            onclick: move |_| on_close.call(()),
            div {
                class: if wide { "modal glass modal-wide" } else { "modal glass" },
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "{title}",
                onclick: move |e| e.stop_propagation(),
                div { class: "modal-head",
                    h3 { class: "modal-title", "{title}" }
                    button {
                        class: "btn-icon",
                        r#type: "button",
                        aria_label: "بستن",
                        onclick: move |_| on_close.call(()),
                        Icon { name: "x", size: 18 }
                    }
                }
                div { class: "modal-body", {children} }
            }
        }
    }
}

#[component]
pub fn ToastHost() -> Element {
    let ctx = use_context::<AppCtx>();
    let toasts = ctx.toasts.read().clone();
    rsx! {
        div { class: "toast-host", aria_live: "polite",
            for toast in toasts {
                div { key: "{toast.id}", class: "toast glass toast-{toast.kind.css()}",
                    span { class: "toast-bar" }
                    span { class: "toast-msg", "{toast.message}" }
                }
            }
        }
    }
}

#[component]
pub fn StatCard(
    title: String,
    value: Element,
    #[props(default = String::new())] sub: String,
    #[props(default = "brand")] accent: &'static str,
    #[props(default = "activity")] icon: &'static str,
) -> Element {
    rsx! {
        div { class: "stat-card glass stat-{accent}",
            div { class: "stat-head",
                span { class: "stat-icon", Icon { name: icon, size: 20 } }
                span { class: "stat-title", "{title}" }
            }
            div { class: "stat-value", {value} }
            if !sub.is_empty() {
                div { class: "stat-sub", "{sub}" }
            }
        }
    }
}

/// Animated count-up number (ease-out, ~550ms). Re-runs whenever `target` changes.
#[component]
pub fn CountUp(
    target: f64,
    #[props(default = false)] percent: bool,
    #[props(default = String::new())] suffix: String,
) -> Element {
    let mut display = use_signal(|| 0.0_f64);
    // Plain Rc<Cell> (not a signal) so reading it inside the reactive effect doesn't loop.
    let generation = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(0u32)));
    use_effect(use_reactive((&target,), move |(target_value,)| {
        let gen = generation.get() + 1;
        generation.set(gen);
        let generation = generation.clone();
        spawn(async move {
            let steps = 12u32;
            for i in 1..=steps {
                gloo_timers::future::TimeoutFuture::new(45).await;
                if generation.get() != gen {
                    return;
                }
                let t = f64::from(i) / f64::from(steps);
                let eased = 1.0 - (1.0 - t).powi(3);
                display.set(target_value * eased);
            }
            if generation.get() == gen {
                display.set(target_value);
            }
        });
    }));
    let v = *display.read();
    let text = if percent {
        fa_percent(v)
    } else {
        fa_number_f64(v)
    };
    rsx! {
        span { class: "count-up", "{text}{suffix}" }
    }
}

#[component]
pub fn EmptyState(
    title: String,
    #[props(default = String::new())] body: String,
    #[props(default = "sparkles")] icon: &'static str,
    #[props(default = String::new())] action_label: String,
    #[props(default = None)] on_action: Option<EventHandler<()>>,
) -> Element {
    rsx! {
        div { class: "empty-state",
            div { class: "empty-icon", Icon { name: icon, size: 34 } }
            div { class: "empty-title", "{title}" }
            if !body.is_empty() {
                div { class: "empty-body", "{body}" }
            }
            if let Some(handler) = on_action {
                if !action_label.is_empty() {
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        onclick: move |_| handler.call(()),
                        "{action_label}"
                    }
                }
            }
        }
    }
}

#[component]
pub fn Loading(
    #[props(default = String::from("در حال بارگذاری…"))] label: String
) -> Element {
    rsx! {
        div { class: "loading-inline",
            span { class: "spin", Icon { name: "loader", size: 18 } }
            span { "{label}" }
        }
    }
}

#[component]
pub fn ErrorBanner(message: String) -> Element {
    rsx! {
        div { class: "error-banner", role: "alert",
            Icon { name: "alert", size: 18 }
            span { "{message}" }
        }
    }
}
