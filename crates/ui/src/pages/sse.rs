//! Live events via Server-Sent Events (EventSource).

use std::cell::RefCell;

use dioxus::prelude::{ReadableExt, WritableExt};
use serde_json::Value;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::{EventSource, MessageEvent};

use crate::state::{AppCtx, LiveEvent, ToastKind};

pub const EVENT_NAMES: [&str; 6] = [
    "call.created",
    "lead.created",
    "lead.stage_changed",
    "appointment.created",
    "appointment.confirmed",
    "appointment.cancelled",
];

thread_local! {
    static CURRENT: RefCell<Option<EventSource>> = const { RefCell::new(None) };
}

/// Open a new EventSource for the current access token, closing the previous one.
pub fn connect(ctx: AppCtx, token: &str) {
    let url = format!("{}/events?access_token={}", crate::api::API_BASE, token);
    CURRENT.with(|cell| {
        if let Some(old) = cell.borrow_mut().take() {
            old.close();
        }
    });
    let Ok(es) = EventSource::new(&url) else {
        return;
    };
    for name in EVENT_NAMES {
        let mut ctx = ctx;
        let closure = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
            let raw = e.data().as_string().unwrap_or_default();
            let value: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
            let event_name = value
                .get("event")
                .and_then(|v| v.as_str())
                .unwrap_or(name)
                .to_string();
            let at = value
                .get("at")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let data = value.get("data").cloned().unwrap_or(Value::Null);
            let id = {
                let current = *ctx.next_id.read();
                ctx.next_id.set(current + 1);
                current
            };
            {
                let mut events = ctx.events.write();
                events.insert(
                    0,
                    LiveEvent {
                        id,
                        event: event_name.clone(),
                        at,
                        data: data.clone(),
                        received_at: String::new(),
                    },
                );
                if events.len() > 50 {
                    events.truncate(50);
                }
            }
            let v = *ctx.data_version.read();
            ctx.data_version.set(v + 1);
            let (kind, msg) = match event_name.as_str() {
                "call.created" => (ToastKind::Info, "تماس جدیدی ثبت شد".to_string()),
                "lead.created" => (ToastKind::Success, "سرنخ جدیدی ثبت شد".to_string()),
                "lead.stage_changed" => {
                    let to = data
                        .get("to")
                        .or_else(|| data.get("stage"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    (
                        ToastKind::Info,
                        format!(
                            "سرنخ به مرحله «{}» منتقل شد",
                            crate::format::stage_label(to)
                        ),
                    )
                }
                "appointment.created" => (ToastKind::Info, "نوبت جدیدی ثبت شد".to_string()),
                "appointment.confirmed" => (
                    ToastKind::Success,
                    "هویت مشتری تأیید شد و نوبت قطعی شد".to_string(),
                ),
                "appointment.cancelled" => (ToastKind::Warning, "نوبتی لغو شد".to_string()),
                _ => (ToastKind::Info, "رویداد جدیدی دریافت شد".to_string()),
            };
            ctx.toast(kind, msg);
        });
        let _ = es.add_event_listener_with_callback(name, closure.as_ref().unchecked_ref());
        closure.forget();
    }
    CURRENT.with(|cell| {
        *cell.borrow_mut() = Some(es);
    });
}

pub fn disconnect() {
    CURRENT.with(|cell| {
        if let Some(old) = cell.borrow_mut().take() {
            old.close();
        }
    });
}
