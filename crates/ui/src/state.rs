//! Global UI state shared through Dioxus context.

use dioxus::prelude::*;
use null_crm_shared::dto::{Role, Tenant, User};

#[derive(Clone, PartialEq, Default)]
pub struct Session {
    pub token: Option<String>,
    pub user: Option<User>,
    pub tenant: Option<Tenant>,
    pub initialized: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToastKind {
    Success,
    Error,
    Info,
    Warning,
}

impl ToastKind {
    pub fn css(&self) -> &'static str {
        match self {
            ToastKind::Success => "success",
            ToastKind::Error => "error",
            ToastKind::Info => "info",
            ToastKind::Warning => "warning",
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub message: String,
    /// True while the exit animation is playing.
    pub leaving: bool,
}

/// Toast lifetime and exit animation duration (mirrors Sonner's 4000ms / 200ms defaults).
pub const TOAST_LIFETIME_MS: u32 = 4000;
pub const TOAST_EXIT_MS: u32 = 200;

#[derive(Clone, PartialEq)]
pub struct LiveEvent {
    pub id: u64,
    pub event: String,
    pub at: String,
    pub data: serde_json::Value,
    pub received_at: String,
}

#[derive(Clone, Copy)]
pub struct AppCtx {
    pub session: Signal<Session>,
    pub toasts: Signal<Vec<Toast>>,
    pub events: Signal<Vec<LiveEvent>>,
    /// Bumped whenever the server pushes an event so pages can refetch.
    pub data_version: Signal<u64>,
    pub next_id: Signal<u64>,
    pub palette_open: Signal<bool>,
    /// Lead id requested by the command palette; Leads page opens its drawer and clears it.
    pub focus_lead: Signal<Option<uuid::Uuid>>,
}

impl AppCtx {
    pub fn toast(&mut self, kind: ToastKind, message: impl Into<String>) {
        let id = *self.next_id.read();
        self.next_id.set(id + 1);
        {
            let mut list = self.toasts.write();
            list.push(Toast {
                id,
                kind,
                message: message.into(),
                leaving: false,
            });
            if list.len() > 3 {
                let overflow = list.len() - 3;
                list.drain(0..overflow);
            }
        }
        let mut toasts = self.toasts;
        // `toast` can be called from JS callbacks (SSE EventSource handler) where no Dioxus
        // scope is on the stack, so we use plain JS timeouts instead of Dioxus tasks.
        // After 4s the toast enters its exit state, and it is removed 200ms later.
        let exit_timer = gloo_timers::callback::Timeout::new(TOAST_LIFETIME_MS, move || {
            {
                let mut list = toasts.write();
                if let Some(t) = list.iter_mut().find(|t| t.id == id) {
                    t.leaving = true;
                }
            }
            let remove_timer = gloo_timers::callback::Timeout::new(TOAST_EXIT_MS, move || {
                toasts.write().retain(|t| t.id != id);
            });
            remove_timer.forget();
        });
        exit_timer.forget();
    }

    pub fn user(&self) -> Option<User> {
        self.session.read().user.clone()
    }

    pub fn role(&self) -> Option<Role> {
        self.session.read().user.as_ref().map(|u| u.role)
    }

    pub fn token(&self) -> Option<String> {
        self.session.read().token.clone()
    }

    pub fn tenant(&self) -> Option<Tenant> {
        self.session.read().tenant.clone()
    }

    pub fn bump(&mut self) {
        let v = *self.data_version.read();
        self.data_version.set(v + 1);
    }
}
