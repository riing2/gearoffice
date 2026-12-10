// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Runtime system environment tools (`system_get_current_date`, `system_get_current_time`,
//! `system_get_timezone`, `system_get_locale`) backed directly by the host OS clock (`clock.rs`).
//!
//! Ensures GearOffice AI NEVER guesses today's date, time, timezone, or relative dates.

use serde_json::{Value, json};

use crate::catalog::{Access, Tool, object};
use crate::clock::{SystemClock, fmt_iso, fmt_vi_slash, format_vi_admin_date, is_leap_year};
use crate::error::ToolError;
use crate::service::Service;

pub(crate) fn read_tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "system_get_current_date",
            description: "Get the real current local date from the OS clock (ISO, slash, formal Vietnamese date, weekday, relative anchors, and optional offset_days).",
            access: Access::Read,
            returns_content: false,
            schema: &|| {
                object(
                    &[(
                        "offset_days",
                        json!({
                            "type": "integer",
                            "description": "Optional signed day offset from today (e.g. -1 for yesterday, 1 for tomorrow, 7 for next week)."
                        }),
                    )],
                    &[],
                )
            },
            run: get_current_date,
        },
        Tool {
            name: "system_get_current_time",
            description: "Get the real current local time and ISO-8601 datetime from the OS clock.",
            access: Access::Read,
            returns_content: false,
            schema: &|| object(&[], &[]),
            run: get_current_time,
        },
        Tool {
            name: "system_get_timezone",
            description: "Get the active OS timezone name and UTC offset.",
            access: Access::Read,
            returns_content: false,
            schema: &|| object(&[], &[]),
            run: get_timezone,
        },
        Tool {
            name: "system_get_locale",
            description: "Get the active OS locale and language settings.",
            access: Access::Read,
            returns_content: false,
            schema: &|| object(&[], &[]),
            run: get_locale,
        },
    ]
}

fn get_current_date(_service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    let snap = SystemClock::now();
    let offset = args.get("offset_days").and_then(Value::as_i64).unwrap_or(0);
    let target = snap.add_days(offset);
    let yest = snap.add_days(-1);
    let tom = snap.add_days(1);
    let eom = snap.end_of_month();
    let (w_start, w_end) = snap.this_week_range();
    let (pw_start, pw_end) = snap.prev_week_range();
    let (nw_start, nw_end) = snap.next_week_range();
    let (pm_start, pm_end) = snap.prev_month_range();
    let (nm_start, nm_end) = snap.next_month_range();

    Ok(json!({
        "iso_date": fmt_iso(target),
        "vi_slash_date": fmt_vi_slash(target),
        "vi_admin_date": format_vi_admin_date(target.0, target.1, target.2),
        "year": target.0,
        "month": target.1,
        "day": target.2,
        "offset_days": offset,
        "today_iso": snap.iso_date(),
        "today_vi_slash": snap.vi_slash_date(),
        "today_vi_admin": snap.vi_admin_date(),
        "weekday_vi": snap.weekday_vi(),
        "yesterday_iso": fmt_iso(yest),
        "tomorrow_iso": fmt_iso(tom),
        "end_of_month_iso": fmt_iso(eom),
        "this_week": { "start": fmt_iso(w_start), "end": fmt_iso(w_end) },
        "prev_week": { "start": fmt_iso(pw_start), "end": fmt_iso(pw_end) },
        "next_week": { "start": fmt_iso(nw_start), "end": fmt_iso(nw_end) },
        "prev_month": { "start": fmt_iso(pm_start), "end": fmt_iso(pm_end) },
        "next_month": { "start": fmt_iso(nm_start), "end": fmt_iso(nm_end) },
        "is_leap_year": is_leap_year(target.0),
        "timezone": snap.timezone_name,
        "utc_offset": snap.utc_offset_iso(),
    }))
}

fn get_current_time(_service: &mut Service, _args: &Value) -> Result<Value, ToolError> {
    let snap = SystemClock::now();
    Ok(json!({
        "time": snap.iso_time(),
        "short_time": snap.short_time(),
        "hour": snap.hour,
        "minute": snap.minute,
        "second": snap.second,
        "iso_datetime": snap.iso_datetime(),
        "timezone": snap.timezone_name,
        "utc_offset": snap.utc_offset_iso(),
    }))
}

fn get_timezone(_service: &mut Service, _args: &Value) -> Result<Value, ToolError> {
    let snap = SystemClock::now();
    Ok(json!({
        "timezone": snap.timezone_name,
        "utc_offset": snap.utc_offset_iso(),
        "utc_offset_minutes": snap.utc_offset_minutes,
    }))
}

fn get_locale(_service: &mut Service, _args: &Value) -> Result<Value, ToolError> {
    let snap = SystemClock::now();
    Ok(json!({
        "locale": snap.locale,
        "language": snap.language,
        "date_format_example": snap.vi_slash_date(),
        "admin_date_example": snap.vi_admin_date(),
    }))
}

