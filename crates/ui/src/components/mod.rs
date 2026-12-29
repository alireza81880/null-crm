//! Shared UI components (Aurora design system).

use dioxus::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, KeyboardEvent};

use crate::format::{fa_number_f64, fa_percent};
use crate::icons::Icon;
use crate::state::AppCtx;

/// Keeps a window `keydown` listener alive while the value is held and removes it on drop.
/// The inner value is shared via `Rc` so the wrapper can be `Clone` as required by `use_hook`.
#[derive(Clone)]
pub struct WindowKeyListener {
    _inner: std::rc::Rc<WindowKeyListenerInner>,
}

struct WindowKeyListenerInner {
    window: web_sys::Window,
    closure: Closure<dyn FnMut(KeyboardEvent)>,
}

impl WindowKeyListener {
    pub fn new(window: web_sys::Window, closure: Closure<dyn FnMut(KeyboardEvent)>) -> Self {
        let _ =
            window.add_event_listener_with_callback("keydown", closure.as_ref().unchecked_ref());
        Self {
            _inner: std::rc::Rc::new(WindowKeyListenerInner { window, closure }),
        }
    }
}

impl Drop for WindowKeyListenerInner {
    fn drop(&mut self) {
        let _ = self
            .window
            .remove_event_listener_with_callback("keydown", self.closure.as_ref().unchecked_ref());
    }
}

/// Accessible modal dialog (WAI-ARIA APG dialog pattern):
/// - Escape closes it
/// - initial focus moves to the first form control inside the dialog
/// - clicking the backdrop closes it; clicks inside do not propagate
#[component]
pub fn Modal(
    title: String,
    on_close: EventHandler<()>,
    children: Element,
    #[props(default = false)] wide: bool,
) -> Element {
    // Escape-to-close listener, cleaned up when the modal unmounts.
    use_hook(move || {
        let window = web_sys::window().expect("browser window");
        let closure = Closure::<dyn FnMut(KeyboardEvent)>::new(move |e: KeyboardEvent| {
            if e.key() == "Escape" {
                on_close.call(());
            }
        });
        WindowKeyListener::new(window, closure)
    });

    // Initial focus: first form control in the dialog (if any).
    use_effect(move || {
        spawn(async move {
            gloo_timers::future::TimeoutFuture::new(30).await;
            let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
                return;
            };
            let Some(modal) = doc.query_selector(".modal").ok().flatten() else {
                return;
            };
            let selector = "input:not([disabled]):not([type='hidden']), select:not([disabled]), textarea:not([disabled])";
            if let Some(el) = modal.query_selector(selector).ok().flatten() {
                if let Some(el) = el.dyn_ref::<HtmlElement>() {
                    let _ = el.focus();
                }
            }
        });
    });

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
        // Mirrors Sonner: polite live region, additions/text only, not atomic.
        div {
            class: "toast-host",
            role: "region",
            aria_label: "اعلان‌ها",
            aria_live: "polite",
            aria_relevant: "additions text",
            aria_atomic: "false",
            for toast in toasts {
                {
                    let class = if toast.leaving {
                        format!("toast glass toast-{} toast-leaving", toast.kind.css())
                    } else {
                        format!("toast glass toast-{}", toast.kind.css())
                    };
                    let kind_icon = match toast.kind {
                        crate::state::ToastKind::Success => "check-circle",
                        crate::state::ToastKind::Error => "alert",
                        crate::state::ToastKind::Warning => "alert",
                        crate::state::ToastKind::Info => "info",
                    };
                    rsx! {
                        div { key: "{toast.id}", class: "{class}", role: "status",
                            span { class: "toast-bar" }
                            span { class: "toast-icon-wrap", Icon { name: kind_icon, size: 16 } }
                            span { class: "toast-msg", "{toast.message}" }
                        }
                    }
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
