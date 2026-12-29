//! Public identity completion page opened from the SMS magic link.
//! No login is required; the one-time token in the URL identifies the appointment.

use dioxus::prelude::*;
use serde_json::{json, Value};

use crate::api;
use crate::components::{ErrorBanner, Loading};
use crate::icons::Icon;

fn field_str<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}

#[component]
pub fn Identity(token: String) -> Element {
    let mut info = use_signal(|| Option::<Value>::None);
    let mut error = use_signal(|| Option::<(u16, String, String)>::None);
    let mut loading = use_signal(|| true);
    let mut last_name = use_signal(String::new);
    let mut national_id = use_signal(String::new);
    let mut consent = use_signal(|| false);
    let mut form_error = use_signal(|| Option::<String>::None);
    let mut national_error = use_signal(|| Option::<String>::None);
    let mut submitting = use_signal(|| false);
    let mut completed = use_signal(|| Option::<Value>::None);
    let mut notif_requested = use_signal(|| false);
    let reload_counter = use_signal(|| 0u64);
    let token_for_load = token.clone();

    // Load the appointment info for this token.
    use_effect(move || {
        let token = token_for_load.clone();
        let _ = reload_counter.read();
        spawn(async move {
            loading.set(true);
            error.set(None);
            match api::public_get(&format!("/public/identity/{token}")).await {
                Ok(resp) => {
                    if resp.status == 200 {
                        info.set(Some(resp.body));
                    } else {
                        let err = api::ApiError::from_response(resp.status, &resp.body);
                        error.set(Some((err.status, err.code, err.message)));
                    }
                }
                Err(e) => error.set(Some((e.status, e.code, e.message))),
            }
            loading.set(false);
        });
    });

    let info_val = info.read().clone();
    let error_val = error.read().clone();
    let completed_val = completed.read().clone();

    rsx! {
        div { class: "identity-page",
            div { class: "aurora-glow aurora-glow-1" }
            div { class: "aurora-glow aurora-glow-2" }
            div { class: "identity-card glass",
                div { class: "login-brand",
                    div { class: "brand-mark", Icon { name: "shield", size: 22 } }
                    div {
                        div { class: "brand-name-sm", "Null CRM" }
                        div { class: "brand-sub", "تکمیل هویت نوبت — پردازش امن و رمزنگاری‌شده" }
                    }
                }

                if loading() {
                    Loading { label: "در حال بررسی لینک…" }
                } else if let Some((status, code, message)) = error_val {
                    div { class: "form-stack",
                        div { class: "empty-state",
                            div { class: "empty-icon", Icon { name: "alert", size: 34 } }
                            div { class: "empty-title",
                                {
                                    match code.as_str() {
                                        "token_used" => "این لینک قبلاً استفاده شده است",
                                        "token_expired" => "اعتبار این لینک به پایان رسیده است",
                                        _ => "این لینک معتبر نیست",
                                    }
                                }
                            }
                            div { class: "empty-body",
                                if code == "token_used" {
                                    "اطلاعات هویتی شما قبلاً ثبت شده و نوبت تأیید شده است."
                                } else if code == "token_expired" {
                                    "لینک‌های تکمیل هویت ۱۵ دقیقه اعتبار دارند. می‌توانید درخواست ارسال لینک جدید کنید."
                                } else {
                                    "{message}"
                                }
                            }
                            if code == "token_expired" || code == "token_used" {
                                if notif_requested() {
                                    div { class: "login-hint",
                                        Icon { name: "check-circle", size: 15 }
                                        span { "درخواست شما ثبت شد؛ پذیرش کسب‌وکار در اسرع وقت لینک جدید را برای شما ارسال می‌کند." }
                                    }
                                } else {
                                    button {
                                        class: "btn btn-primary",
                                        r#type: "button",
                                        onclick: move |_| notif_requested.set(true),
                                        "درخواست لینک جدید"
                                    }
                                }
                            }
                        }
                        div { class: "identity-foot", "کد خطا: {code} · وضعیت {status}" }
                    }
                } else if let Some(done) = completed_val {
                    div { class: "identity-success",
                        div { class: "success-circle", Icon { name: "check", size: 34 } }
                        h2 { class: "identity-title", "نوبت شما تأیید شد" }
                        p { class: "identity-sub", "اطلاعات هویتی شما به‌صورت رمزنگاری‌شده ثبت شد و نوبت قطعی گردید." }
                        div { class: "identity-summary", style: "width: 100%",
                            div { class: "detail-cell",
                                div { class: "detail-label", "تاریخ" }
                                div { class: "detail-value", "{field_str(&done, \"jalali_date\")}" }
                            }
                            div { class: "detail-cell",
                                div { class: "detail-label", "ساعت" }
                                div { class: "detail-value mono", dir: "ltr", "{field_str(&done, \"time_local\")}" }
                            }
                        }
                        div { class: "identity-foot", "می‌توانید این صفحه را ببندید. پذیرش کسب‌وکار نوبت شما را در فهرست خود می‌بیند." }
                    }
                } else if let Some(info) = info_val {
                    {
                        let business = field_str(&info, "business_name").to_string();
                        let service = field_str(&info, "service_name").to_string();
                        let jalali = field_str(&info, "jalali_date").to_string();
                        let time = field_str(&info, "time_local").to_string();
                        let first_name = field_str(&info, "first_name").to_string();
                        rsx! {
                            div { class: "identity-head",
                                h1 { class: "identity-title", "{business}" }
                                p { class: "identity-sub", "برای قطعی‌شدن نوبت، نام خانوادگی و کد ملی خود را وارد کنید." }
                            }
                            div { class: "identity-summary",
                                div { class: "detail-cell",
                                    div { class: "detail-label", "خدمت" }
                                    div { class: "detail-value", "{service}" }
                                }
                                div { class: "detail-cell",
                                    div { class: "detail-label", "نام" }
                                    div { class: "detail-value", {if first_name.is_empty() { "—".to_string() } else { first_name.clone() }} }
                                }
                                div { class: "detail-cell",
                                    div { class: "detail-label", "تاریخ" }
                                    div { class: "detail-value", "{jalali}" }
                                }
                                div { class: "detail-cell",
                                    div { class: "detail-label", "ساعت" }
                                    div { class: "detail-value mono", dir: "ltr", "{time}" }
                                }
                            }
                            form {
                                class: "form-stack",
                                onsubmit: move |evt| {
                                    evt.prevent_default();
                                    if submitting() { return; }
                                    national_error.set(None);
                                    form_error.set(None);
                                    let ln = last_name.read().trim().to_string();
                                    let nid = national_id.read().trim().to_string();
                                    if ln.chars().count() < 2 {
                                        form_error.set(Some("نام خانوادگی باید حداقل ۲ کاراکتر باشد.".to_string()));
                                        return;
                                    }
                                    if nid.len() != 10 || !nid.chars().all(|c| c.is_ascii_digit()) {
                                        national_error.set(Some("کد ملی باید ۱۰ رقم باشد. مثال: 0012345679".to_string()));
                                        return;
                                    }
                                    if !consent() {
                                        form_error.set(Some("برای ادامه، رضایت خود را برای پردازش اطلاعات هویتی اعلام کنید.".to_string()));
                                        return;
                                    }
                                    let token = token.clone();
                                    spawn(async move {
                                        submitting.set(true);
                                        match api::public_post(&format!("/public/identity/{token}"), json!({
                                            "last_name": ln,
                                            "national_id": nid,
                                            "consent": true,
                                        })).await {
                                            Ok(resp) => {
                                                submitting.set(false);
                                                if resp.status == 200 {
                                                    completed.set(Some(resp.body));
                                                } else {
                                                    let err = api::ApiError::from_response(resp.status, &resp.body);
                                                    if err.code == "invalid_national_id" {
                                                        national_error.set(Some(err.message));
                                                    } else if err.status == 410 {
                                                        error.set(Some((err.status, err.code, err.message)));
                                                    } else {
                                                        form_error.set(Some(err.message));
                                                    }
                                                }
                                            }
                                            Err(e) => {
                                                submitting.set(false);
                                                form_error.set(Some(e.message));
                                            }
                                        }
                                    });
                                },
                                div { class: "field",
                                    label { r#for: "identity-last-name", "نام خانوادگی" }
                                    input {
                                        id: "identity-last-name",
                                        class: "input",
                                        r#type: "text",
                                        maxlength: "64",
                                        placeholder: "رضایی",
                                        autocomplete: "family-name",
                                        value: "{last_name}",
                                        oninput: move |e| last_name.set(e.value()),
                                    }
                                }
                                div { class: "field",
                                    label { r#for: "identity-national-id", "کد ملی" }
                                    input {
                                        id: "identity-national-id",
                                        class: "input input-ltr",
                                        r#type: "text",
                                        inputmode: "numeric",
                                        maxlength: "10",
                                        placeholder: "0012345679",
                                        dir: "ltr",
                                        autocomplete: "off",
                                        aria_invalid: if national_error.read().is_some() { "true" } else { "false" },
                                        aria_describedby: "identity-national-id-error identity-national-id-hint",
                                        value: "{national_id}",
                                        oninput: move |e| national_id.set(e.value()),
                                    }
                                    if let Some(err) = national_error.read().as_ref() {
                                        div { id: "identity-national-id-error", class: "field-error", role: "alert", "{err}" }
                                    }
                                    div { id: "identity-national-id-hint", class: "field-hint", "کد ملی فقط برای ثبت نوبت به‌صورت رمزنگاری‌شده ذخیره می‌شود و هرگز در تماس صوتی پرسیده نمی‌شود." }
                                }
                                label { class: "checkbox-row",
                                    input {
                                        r#type: "checkbox",
                                        checked: consent(),
                                        onchange: move |e| consent.set(e.checked()),
                                    }
                                    span { "با پردازش نام خانوادگی و کد ملی خود فقط برای ثبت این نوبت موافقم." }
                                }
                                if let Some(err) = form_error.read().as_ref() {
                                    ErrorBanner { message: err.clone() }
                                }
                                button {
                                    class: "btn btn-primary btn-block",
                                    r#type: "submit",
                                    disabled: submitting(),
                                    if submitting() { span { class: "spin", Icon { name: "loader", size: 16 } } }
                                    "تأیید نوبت"
                                }
                            }
                            div { class: "identity-foot",
                                "این لینک یک‌بارمصرف است و پس از ثبت اطلاعات غیرفعال می‌شود."
                            }
                        }
                    }
                }
            }
        }
    }
}
