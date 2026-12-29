//! "Null Aurora" icon set — custom icons drawn for Null CRM.
//!
//! Design language (documented so every icon stays consistent):
//! - 24×24 canvas with a 2px safe margin; geometry sits on whole/half pixels.
//! - 1.75px centered strokes, round caps and round joins.
//! - Corner-radius vocabulary: 3px for containers ≥ 12px, 2px for medium parts, 1px for details.
//! - At least 2px gap between distinct elements; at most ~5 elements per icon (low density).
//! - Duotone accent: a ~10% `currentColor` fill behind the main shape (two-layer idea).
//! - Signature "Null dot": a small filled dot (r≈1.05) marking the focal point of key icons.

use dioxus::prelude::*;

const STROKE_WIDTH: &str = "1.75";

#[component]
pub fn Icon(name: &'static str, #[props(default = 18)] size: u32) -> Element {
    rsx! {
        svg {
            class: "icon icon-{name}",
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: STROKE_WIDTH,
            stroke_linecap: "round",
            stroke_linejoin: "round",
            "aria-hidden": "true",
            "focusable": "false",
            {icon_paths(name)}
        }
    }
}

fn icon_paths(name: &str) -> Element {
    match name {
        "logo" => rsx! {
            path {
                d: "M12 2.8 19.8 7.3v9.4L12 21.2 4.2 16.7V7.3z",
                fill: "currentColor",
                fill_opacity: "0.12",
                stroke: "none",
            }
            path { d: "M12 2.8 19.8 7.3v9.4L12 21.2 4.2 16.7V7.3z" }
            path { d: "M8.8 14.8V9.2l6.4 5.6V9.2" }
            circle { cx: "12", cy: "5.6", r: "1", fill: "currentColor", stroke: "none" }
        },
        "dashboard" => rsx! {
            rect { x: "3.6", y: "3.6", width: "6.8", height: "6.8", rx: "2", fill: "currentColor", fill_opacity: "0.12", stroke: "none" }
            rect { x: "3.6", y: "3.6", width: "6.8", height: "6.8", rx: "2" }
            rect { x: "13.6", y: "3.6", width: "6.8", height: "4.6", rx: "2" }
            rect { x: "13.6", y: "11.6", width: "6.8", height: "8.8", rx: "2" }
            rect { x: "3.6", y: "13.6", width: "6.8", height: "6.8", rx: "2" }
            circle { cx: "17", cy: "16", r: "1.05", fill: "currentColor", stroke: "none" }
        },
        "leads" => rsx! {
            circle { cx: "9", cy: "8", r: "3.4", fill: "currentColor", fill_opacity: "0.12", stroke: "none" }
            circle { cx: "9", cy: "8", r: "3.4" }
            path { d: "M3.4 19.6c0-3.1 2.5-5.1 5.6-5.1s5.6 2 5.6 5.1" }
            circle { cx: "17", cy: "9.4", r: "2.5" }
            path { d: "M16 14.8c2.7-.2 4.7 1.6 4.7 4.2" }
            circle { cx: "17", cy: "9.4", r: "1", fill: "currentColor", stroke: "none" }
        },
        "kanban" => rsx! {
            rect { x: "9.6", y: "8.4", width: "4.8", height: "7.4", rx: "1.4", fill: "currentColor", fill_opacity: "0.12", stroke: "none" }
            rect { x: "3.6", y: "4.2", width: "16.8", height: "15.6", rx: "3.4" }
            line { x1: "8.6", y1: "8.4", x2: "8.6", y2: "15.6" }
            line { x1: "12", y1: "8.4", x2: "12", y2: "12.4" }
            line { x1: "15.4", y1: "8.4", x2: "15.4", y2: "14" }
        },
        "calendar" => rsx! {
            rect { x: "3.8", y: "5.2", width: "16.4", height: "15", rx: "3.4", fill: "currentColor", fill_opacity: "0.08", stroke: "none" }
            rect { x: "3.8", y: "5.2", width: "16.4", height: "15", rx: "3.4" }
            line { x1: "8.2", y1: "3.2", x2: "8.2", y2: "6.8" }
            line { x1: "15.8", y1: "3.2", x2: "15.8", y2: "6.8" }
            line { x1: "3.8", y1: "9.9", x2: "20.2", y2: "9.9" }
            circle { cx: "12", cy: "14.8", r: "1.5", fill: "currentColor", stroke: "none" }
        },
        "settings" => rsx! {
            circle { cx: "12", cy: "12", r: "3", fill: "currentColor", fill_opacity: "0.12", stroke: "none" }
            circle { cx: "12", cy: "12", r: "3" }
            line { x1: "12", y1: "6", x2: "12", y2: "3.7" }
            line { x1: "16.24", y1: "7.76", x2: "17.87", y2: "6.13" }
            line { x1: "18", y1: "12", x2: "20.3", y2: "12" }
            line { x1: "16.24", y1: "16.24", x2: "17.87", y2: "17.87" }
            line { x1: "12", y1: "18", x2: "12", y2: "20.3" }
            line { x1: "7.76", y1: "16.24", x2: "6.13", y2: "17.87" }
            line { x1: "6", y1: "12", x2: "3.7", y2: "12" }
            line { x1: "7.76", y1: "7.76", x2: "6.13", y2: "6.13" }
            circle { cx: "12", cy: "12", r: "1.05", fill: "currentColor", stroke: "none" }
        },
        "search" => rsx! {
            circle { cx: "10.8", cy: "10.8", r: "6.2", fill: "currentColor", fill_opacity: "0.08", stroke: "none" }
            circle { cx: "10.8", cy: "10.8", r: "6.2" }
            line { x1: "15.4", y1: "15.4", x2: "20", y2: "20" }
        },
        "bell" => rsx! {
            path {
                d: "M6.6 10.4a5.4 5.4 0 0 1 10.8 0c0 2.7.8 4.3 1.8 5.4H4.8c1-1.1 1.8-2.7 1.8-5.4z",
                fill: "currentColor",
                fill_opacity: "0.1",
                stroke: "none",
            }
            path { d: "M6.6 10.4a5.4 5.4 0 0 1 10.8 0c0 2.7.8 4.3 1.8 5.4H4.8c1-1.1 1.8-2.7 1.8-5.4z" }
            path { d: "M10.2 18.6a1.9 1.9 0 0 0 3.6 0" }
            circle { cx: "12", cy: "3.1", r: "1", fill: "currentColor", stroke: "none" }
        },
        "plus" => rsx! {
            line { x1: "12", y1: "5.2", x2: "12", y2: "18.8" }
            line { x1: "5.2", y1: "12", x2: "18.8", y2: "12" }
        },
        "x" => rsx! {
            line { x1: "6.6", y1: "6.6", x2: "17.4", y2: "17.4" }
            line { x1: "17.4", y1: "6.6", x2: "6.6", y2: "17.4" }
        },
        "check" => rsx! {
            polyline { points: "5 12.6 10 17.4 19 7.2" }
        },
        "check-circle" => rsx! {
            circle { cx: "12", cy: "12", r: "8.4", fill: "currentColor", fill_opacity: "0.08", stroke: "none" }
            circle { cx: "12", cy: "12", r: "8.4" }
            polyline { points: "8.2 12.4 11 15.1 15.9 9.6" }
        },
        "chevron-right" => rsx! {
            polyline { points: "9.5 6 15.5 12 9.5 18" }
        },
        "chevron-left" => rsx! {
            polyline { points: "14.5 6 8.5 12 14.5 18" }
        },
        "chevron-down" => rsx! {
            polyline { points: "6 9.5 12 15.5 18 9.5" }
        },
        "logout" => rsx! {
            path { d: "M9.8 4.4H6.6A2.6 2.6 0 0 0 4 7v10a2.6 2.6 0 0 0 2.6 2.6h3.2" }
            polyline { points: "14.2 8.2 18 12 14.2 15.8" }
            line { x1: "18", y1: "12", x2: "9.4", y2: "12" }
        },
        "phone" => rsx! {
            path {
                d: "M5.2 3.6h2.4c.8 0 1.4.5 1.6 1.3l.7 3c.1.6 0 1.2-.5 1.6L7.9 11c1 2.6 3.1 4.7 5.7 5.7l1.5-1.5c.4-.4 1-.6 1.6-.5l3 .7c.8.2 1.3.8 1.3 1.6v2.4c0 1.1-.9 1.9-2 1.8-8.5-.6-15.3-7.4-15.9-15.9-.1-1.1.7-2 2.1-1.7z",
                fill: "currentColor",
                fill_opacity: "0.08",
                stroke: "none",
            }
            path { d: "M5.2 3.6h2.4c.8 0 1.4.5 1.6 1.3l.7 3c.1.6 0 1.2-.5 1.6L7.9 11c1 2.6 3.1 4.7 5.7 5.7l1.5-1.5c.4-.4 1-.6 1.6-.5l3 .7c.8.2 1.3.8 1.3 1.6v2.4c0 1.1-.9 1.9-2 1.8-8.5-.6-15.3-7.4-15.9-15.9-.1-1.1.7-2 2.1-1.7z" }
        },
        "message" => rsx! {
            path {
                d: "M5.2 4.6h13.6a2.6 2.6 0 0 1 2.6 2.6v7.6a2.6 2.6 0 0 1-2.6 2.6h-6.6L7.4 20.8v-3.4H5.2a2.6 2.6 0 0 1-2.6-2.6V7.2a2.6 2.6 0 0 1 2.6-2.6z",
                fill: "currentColor",
                fill_opacity: "0.08",
                stroke: "none",
            }
            path { d: "M5.2 4.6h13.6a2.6 2.6 0 0 1 2.6 2.6v7.6a2.6 2.6 0 0 1-2.6 2.6h-6.6L7.4 20.8v-3.4H5.2a2.6 2.6 0 0 1-2.6-2.6V7.2a2.6 2.6 0 0 1 2.6-2.6z" }
            circle { cx: "8.4", cy: "11", r: "1.05", fill: "currentColor", stroke: "none" }
            circle { cx: "12", cy: "11", r: "1.05", fill: "currentColor", stroke: "none" }
            circle { cx: "15.6", cy: "11", r: "1.05", fill: "currentColor", stroke: "none" }
        },
        "clock" => rsx! {
            circle { cx: "12", cy: "12", r: "8.4", fill: "currentColor", fill_opacity: "0.08", stroke: "none" }
            circle { cx: "12", cy: "12", r: "8.4" }
            polyline { points: "12 7.6 12 12.2 15.4 14" }
            circle { cx: "12", cy: "12", r: "1", fill: "currentColor", stroke: "none" }
        },
        "alert" => rsx! {
            path { d: "M12 4.4l8.1 14a1.6 1.6 0 0 1-1.4 2.4H5.3a1.6 1.6 0 0 1-1.4-2.4z" }
            line { x1: "12", y1: "9.6", x2: "12", y2: "13.8" }
            circle { cx: "12", cy: "17", r: "1", fill: "currentColor", stroke: "none" }
        },
        "sparkles" => rsx! {
            path {
                d: "M10.5 3.6l1.8 5.1 5.1 1.8-5.1 1.8-1.8 5.1-1.8-5.1L3.6 10.5l5.1-1.8z",
                fill: "currentColor",
                fill_opacity: "0.12",
                stroke: "none",
            }
            path { d: "M10.5 3.6l1.8 5.1 5.1 1.8-5.1 1.8-1.8 5.1-1.8-5.1L3.6 10.5l5.1-1.8z" }
            path { d: "M18.2 14.4l.9 2.2 2.2.9-2.2.9-.9 2.2-.9-2.2-2.2-.9 2.2-.9z" }
            circle { cx: "18.2", cy: "6.2", r: "1.05", fill: "currentColor", stroke: "none" }
        },
        "refresh" => rsx! {
            path { d: "M4.6 10.2A7.8 7.8 0 0 1 18.9 7.6" }
            polyline { points: "19.2 3.6 19.2 7.8 15 7.8" }
            path { d: "M19.4 13.8A7.8 7.8 0 0 1 5.1 16.4" }
            polyline { points: "4.8 20.4 4.8 16.2 9 16.2" }
        },
        "trash" => rsx! {
            path { d: "M4.4 6.6h15.2" }
            path { d: "M9.4 6.6V4.8a1.4 1.4 0 0 1 1.4-1.4h2.4a1.4 1.4 0 0 1 1.4 1.4v1.8" }
            path { d: "M6.4 6.6l.9 12.2a1.8 1.8 0 0 0 1.8 1.7h5.8a1.8 1.8 0 0 0 1.8-1.7l.9-12.2" }
            line { x1: "10.2", y1: "10.6", x2: "10.2", y2: "16.6" }
            line { x1: "13.8", y1: "10.6", x2: "13.8", y2: "16.6" }
        },
        "edit" => rsx! {
            path { d: "M4 20l1-4 11.4-11.4a2.1 2.1 0 0 1 3 3L8 19l-4 1z" }
            line { x1: "14.4", y1: "5.6", x2: "18.4", y2: "9.6" }
        },
        "user-plus" => rsx! {
            circle { cx: "9.6", cy: "8", r: "3.4", fill: "currentColor", fill_opacity: "0.12", stroke: "none" }
            circle { cx: "9.6", cy: "8", r: "3.4" }
            path { d: "M3.4 19.8c0-3.2 2.6-5.4 6.2-5.4s6.2 2.2 6.2 5.4" }
            line { x1: "19", y1: "8", x2: "19", y2: "14" }
            line { x1: "16", y1: "11", x2: "22", y2: "11" }
        },
        "link" => rsx! {
            path { d: "M10.2 13.8a4.6 4.6 0 0 0 6.5.3l2.4-2.4a4.6 4.6 0 0 0-6.5-6.5l-1.4 1.4" }
            path { d: "M13.8 10.2a4.6 4.6 0 0 0-6.5-.3l-2.4 2.4a4.6 4.6 0 0 0 6.5 6.5l1.4-1.4" }
            circle { cx: "12", cy: "12", r: "1.05", fill: "currentColor", stroke: "none" }
        },
        "shield" => rsx! {
            path {
                d: "M12 3.2l7.4 2.9v5.5c0 4.4-3 7.9-7.4 9.4-4.4-1.5-7.4-5-7.4-9.4V6.1z",
                fill: "currentColor",
                fill_opacity: "0.1",
                stroke: "none",
            }
            path { d: "M12 3.2l7.4 2.9v5.5c0 4.4-3 7.9-7.4 9.4-4.4-1.5-7.4-5-7.4-9.4V6.1z" }
            polyline { points: "8.8 12.2 11.2 14.6 15.4 10.2" }
        },
        "activity" => rsx! {
            polyline { points: "2.8 12 6.6 12 9.4 5.4 13.6 18.6 16.4 12 21.2 12" }
        },
        "arrow-right" => rsx! {
            line { x1: "4.8", y1: "12", x2: "19.2", y2: "12" }
            polyline { points: "13.4 6.2 19.2 12 13.4 17.8" }
        },
        "arrow-left" => rsx! {
            line { x1: "19.2", y1: "12", x2: "4.8", y2: "12" }
            polyline { points: "10.6 6.2 4.8 12 10.6 17.8" }
        },
        "external" => rsx! {
            path { d: "M13.6 4.4h6v6" }
            line { x1: "19.6", y1: "4.4", x2: "11", y2: "13" }
            path { d: "M18 13.8v4.6a1.8 1.8 0 0 1-1.8 1.8H5.4a1.8 1.8 0 0 1-1.8-1.8V7.6a1.8 1.8 0 0 1 1.8-1.8H10" }
        },
        "loader" => rsx! {
            path { d: "M12 3.4a8.6 8.6 0 1 0 8.6 8.6" }
        },
        "lock" => rsx! {
            rect { x: "4.6", y: "10.4", width: "14.8", height: "10", rx: "3", fill: "currentColor", fill_opacity: "0.08", stroke: "none" }
            rect { x: "4.6", y: "10.4", width: "14.8", height: "10", rx: "3" }
            path { d: "M8.4 10.4V7.8a3.6 3.6 0 0 1 7.2 0v2.6" }
            circle { cx: "12", cy: "15.4", r: "1.2", fill: "currentColor", stroke: "none" }
        },
        "eye" => rsx! {
            path { d: "M2.6 12S6.2 5.6 12 5.6 21.4 12 21.4 12 17.8 18.4 12 18.4 2.6 12 2.6 12z" }
            circle { cx: "12", cy: "12", r: "3.1" }
            circle { cx: "12", cy: "12", r: "1.05", fill: "currentColor", stroke: "none" }
        },
        "send" => rsx! {
            path { d: "M20.6 3.4L10.4 13.6" }
            path { d: "M20.6 3.4l-6 17.2-4.2-7-7-4.2z" }
        },
        "menu" => rsx! {
            line { x1: "4.4", y1: "7", x2: "19.6", y2: "7" }
            line { x1: "4.4", y1: "12", x2: "19.6", y2: "12" }
            line { x1: "4.4", y1: "17", x2: "19.6", y2: "17" }
        },
        "info" => rsx! {
            circle { cx: "12", cy: "12", r: "8.6" }
            line { x1: "12", y1: "11", x2: "12", y2: "16" }
            circle { cx: "12", cy: "7.8", r: "1.05", fill: "currentColor", stroke: "none" }
        },
        "building" => rsx! {
            rect { x: "5", y: "3.4", width: "14", height: "17.2", rx: "2.4", fill: "currentColor", fill_opacity: "0.08", stroke: "none" }
            rect { x: "5", y: "3.4", width: "14", height: "17.2", rx: "2.4" }
            circle { cx: "9.4", cy: "8", r: "0.95", fill: "currentColor", stroke: "none" }
            circle { cx: "14.6", cy: "8", r: "0.95", fill: "currentColor", stroke: "none" }
            circle { cx: "9.4", cy: "12", r: "0.95", fill: "currentColor", stroke: "none" }
            circle { cx: "14.6", cy: "12", r: "0.95", fill: "currentColor", stroke: "none" }
            path { d: "M10.2 20.6v-3.4a1.8 1.8 0 0 1 3.6 0v3.4" }
        },
        _ => rsx! {
            circle { cx: "12", cy: "12", r: "8.4" }
            circle { cx: "12", cy: "12", r: "1.05", fill: "currentColor", stroke: "none" }
        },
    }
}
