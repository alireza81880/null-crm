//! Pages of the Null CRM web UI.

pub mod calendar;
pub mod dashboard;
pub mod identity;
pub mod layout;
pub mod leads;
pub mod login;
pub mod notfound;
pub mod settings;
pub mod sse;

pub use crate::Route;
pub use calendar::Calendar;
pub use dashboard::Dashboard;
pub use identity::Identity;
pub use layout::Shell;
pub use leads::Leads;
pub use login::Login;
pub use notfound::NotFound;
pub use settings::Settings;
