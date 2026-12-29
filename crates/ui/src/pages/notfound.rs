//! 404 page.

use dioxus::prelude::*;

use crate::icons::Icon;
use crate::pages::Route;

#[component]
pub fn NotFound(segments: Vec<String>) -> Element {
    let _ = segments;
    rsx! {
        div { class: "login-page",
            div { class: "login-card glass",
                div { class: "empty-state",
                    div { class: "empty-icon", Icon { name: "alert", size: 34 } }
                    div { class: "empty-title", "صفحه مورد نظر پیدا نشد" }
                    div { class: "empty-body", "آدرس واردشده وجود ندارد یا جابه‌جا شده است." }
                    Link { to: Route::Dashboard {}, class: "btn btn-primary", "بازگشت به داشبورد" }
                }
            }
        }
    }
}
