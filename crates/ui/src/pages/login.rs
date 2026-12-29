//! Login page (phone + password).

use dioxus::prelude::*;

use crate::api;
use crate::components::ErrorBanner;
use crate::icons::Icon;
use crate::pages::Route;
use crate::state::AppCtx;

#[component]
pub fn Login() -> Element {
    let ctx = use_context::<AppCtx>();
    let nav = use_navigator();
    let mut phone = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut error = use_signal(|| Option::<String>::None);
    let mut loading = use_signal(|| false);

    // Already logged in → go to dashboard.
    use_effect(move || {
        let session = ctx.session.read();
        if session.initialized && session.user.is_some() {
            drop(session);
            nav.replace(Route::Dashboard {});
        }
    });

    let initialized = ctx.session.read().initialized;
    let button_label = if loading() {
        "در حال ورود…"
    } else {
        "ورود به داشبورد"
    };

    rsx! {
        div { class: "login-page",
            div { class: "aurora-glow aurora-glow-1" }
            div { class: "aurora-glow aurora-glow-2" }
            div { class: "login-card glass",
                div { class: "login-brand",
                    div { class: "brand-mark brand-mark-lg", Icon { name: "logo", size: 30 } }
                    div {
                        h1 { class: "brand-name", "Null CRM" }
                        p { class: "brand-tagline", "CRM سبک همراه دستیار صوتی — تماس، سرنخ و نوبت در یک تقویم شمسی" }
                    }
                }
                if !initialized {
                    div { class: "loading-inline", span { class: "spin", Icon { name: "loader", size: 18 } } span { "در حال بررسی نشست…" } }
                } else {
                    form {
                        class: "form-stack",
                        onsubmit: move |evt| {
                            evt.prevent_default();
                            spawn(async move {
                                error.set(None);
                                let p = phone.read().trim().to_string();
                                let pw = password.read().clone();
                                if p.is_empty() || pw.is_empty() {
                                    error.set(Some("شماره موبایل و رمز عبور را وارد کنید.".to_string()));
                                    return;
                                }
                                loading.set(true);
                                match api::login(ctx, &p, &pw).await {
                                    Ok(_user) => {
                                        loading.set(false);
                                        nav.replace(Route::Dashboard {});
                                    }
                                    Err(e) => {
                                        loading.set(false);
                                        error.set(Some(e.message));
                                    }
                                }
                            });
                        },
                        div { class: "field",
                            label { r#for: "login-phone", "شماره موبایل" }
                            input {
                                id: "login-phone",
                                class: "input input-ltr",
                                r#type: "tel",
                                inputmode: "numeric",
                                autocomplete: "username",
                                autofocus: true,
                                maxlength: "11",
                                placeholder: "09120000001",
                                dir: "ltr",
                                value: "{phone}",
                                oninput: move |e| phone.set(e.value()),
                            }
                        }
                        div { class: "field",
                            label { r#for: "login-password", "رمز عبور" }
                            input {
                                id: "login-password",
                                class: "input input-ltr",
                                r#type: "password",
                                autocomplete: "current-password",
                                placeholder: "••••••••",
                                dir: "ltr",
                                value: "{password}",
                                oninput: move |e| password.set(e.value()),
                            }
                        }
                        if let Some(err) = error.read().as_ref() {
                            ErrorBanner { message: err.clone() }
                        }
                        button {
                            class: "btn btn-primary btn-block",
                            r#type: "submit",
                            disabled: loading(),
                            if loading() {
                                span { class: "spin", Icon { name: "loader", size: 16 } }
                            }
                            "{button_label}"
                        }
                    }
                    div { class: "login-hint",
                        Icon { name: "info", size: 15 }
                        span { "حساب آزمایشی دمو: ۰۹۱۲۰۰۰۰۰۰۱ / Demo@12345" }
                    }
                }
            }
        }
    }
}
