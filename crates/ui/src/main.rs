#![allow(non_snake_case)]

mod api;
mod components;
mod format;
mod icons;
mod pages;
mod state;

use dioxus::prelude::*;

use components::ToastHost;
use pages::{Calendar, Dashboard, Identity, Leads, Login, NotFound, Settings, Shell};
use state::AppCtx;

const AURORA_CSS: Asset = asset!("/assets/aurora.css");

fn main() {
    console_error_panic_hook::set_once();
    if let Some(root) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
    {
        let _ = root.set_attribute("dir", "rtl");
        let _ = root.set_attribute("lang", "fa");
    }
    dioxus::launch(App);
}

#[derive(Routable, Clone, PartialEq, Debug)]
pub enum Route {
    #[layout(Shell)]
    #[route("/")]
    Dashboard {},
    #[route("/leads")]
    Leads {},
    #[route("/calendar")]
    Calendar {},
    #[route("/settings")]
    Settings {},
    #[end_layout]
    #[route("/login")]
    Login {},
    #[route("/identity/:token")]
    Identity { token: String },
    #[route("/:..segments")]
    NotFound { segments: Vec<String> },
}

#[component]
fn App() -> Element {
    // Signals are created in the App scope so they live as long as the router and its pages.
    let ctx = AppCtx {
        session: use_signal(state::Session::default),
        toasts: use_signal(Vec::new),
        events: use_signal(Vec::new),
        data_version: use_signal(|| 0u64),
        next_id: use_signal(|| 1u64),
        palette_open: use_signal(|| false),
        focus_lead: use_signal(|| None),
    };
    use_context_provider(|| ctx);
    let ctx = use_context::<AppCtx>();
    use_effect(move || {
        if !ctx.session.read().initialized {
            spawn(async move {
                api::initialize_session(ctx).await;
            });
        }
    });
    rsx! {
        document::Link { rel: "stylesheet", href: AURORA_CSS }
        document::Title { "Null CRM | مدیریت هوشمند مشتری" }
        Router::<Route> {}
        ToastHost {}
    }
}
