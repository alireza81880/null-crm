//! Availability engine: business hours (Asia/Tehran, Saturday = 0), booked slots, buffers.

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use null_crm_shared::dto::{AvailabilityResponse, Service, Slot};
use null_crm_shared::jalali::{format_jalali_iso, weekday_index};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::db;
use crate::error::ApiError;

pub const TEHRAN: Tz = chrono_tz::Asia::Tehran;
/// How many days ahead we search when suggesting alternative slots.
pub const ALTERNATIVE_SEARCH_DAYS: i64 = 14;

pub fn local_to_utc(date: NaiveDate, time: NaiveTime) -> DateTime<Utc> {
    let ldt = date.and_time(time);
    match TEHRAN.from_local_datetime(&ldt) {
        chrono::LocalResult::Single(dt) => dt.with_timezone(&Utc),
        chrono::LocalResult::Ambiguous(a, _) => a.with_timezone(&Utc),
        chrono::LocalResult::None => Utc.from_utc_datetime(&ldt),
    }
}

pub fn utc_to_local(utc: DateTime<Utc>) -> DateTime<Tz> {
    utc.with_timezone(&TEHRAN)
}

pub fn local_date_of(utc: DateTime<Utc>) -> NaiveDate {
    utc_to_local(utc).date_naive()
}

/// Format a UTC instant as local `HH:MM`.
pub fn local_hhmm(utc: DateTime<Utc>) -> String {
    utc_to_local(utc).format("%H:%M").to_string()
}

/// Parse strict `HH:MM`.
pub fn parse_hhmm(s: &str) -> Option<NaiveTime> {
    if s.len() != 5 || s.as_bytes()[2] != b':' {
        return None;
    }
    let h: u32 = s[0..2].parse().ok()?;
    let m: u32 = s[3..5].parse().ok()?;
    NaiveTime::from_hms_opt(h, m, 0)
}

/// Start of a Tehran calendar day in UTC.
pub fn tehran_day_start(date: NaiveDate) -> DateTime<Utc> {
    local_to_utc(date, NaiveTime::from_hms_opt(0, 0, 0).expect("valid time"))
}

/// Dos intervals overlap, taking the service buffer into account.
/// A service occupies `[start, end + buffer]`.
pub fn slot_overlaps(
    new_start: DateTime<Utc>,
    new_end: DateTime<Utc>,
    new_buffer_min: i32,
    appt_start: DateTime<Utc>,
    appt_end: DateTime<Utc>,
    appt_buffer_min: i32,
) -> bool {
    let new_occupied_end = new_end + Duration::minutes(i64::from(new_buffer_min));
    let appt_occupied_end = appt_end + Duration::minutes(i64::from(appt_buffer_min));
    new_start < appt_occupied_end && appt_start < new_occupied_end
}

pub async fn load_service(
    tx: &mut Transaction<'_, Postgres>,
    service_id: Uuid,
) -> Result<Option<Service>, sqlx::Error> {
    let row: Option<(Uuid, String, i32, i32, bool)> = sqlx::query_as(
        "SELECT id, name, duration_min, buffer_min, active FROM services WHERE id = $1",
    )
    .bind(service_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(
        row.map(|(id, name, duration_min, buffer_min, active)| Service {
            id,
            name,
            duration_min,
            buffer_min,
            active,
        }),
    )
}

/// Does `[start, end]` fit entirely inside one open business-hours window of the resource?
pub async fn within_business_hours(
    tx: &mut Transaction<'_, Postgres>,
    resource_id: Uuid,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let lstart = utc_to_local(start);
    let lend = utc_to_local(end);
    let date = lstart.date_naive();
    let end_date = lend.date_naive();
    let midnight = NaiveTime::from_hms_opt(0, 0, 0).expect("valid time");
    let end_time = if end_date == date {
        lend.time()
    } else if end_date == date + Duration::days(1) && lend.time() == midnight {
        NaiveTime::from_hms_opt(23, 59, 59).expect("valid time")
    } else {
        return Ok(false);
    };
    let weekday = i16::from(weekday_index(date));
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM business_hours \
         WHERE resource_id = $1 AND weekday = $2 AND NOT is_closed \
           AND start_local <= $3 AND end_local >= $4)",
    )
    .bind(resource_id)
    .bind(weekday)
    .bind(lstart.time())
    .bind(end_time)
    .fetch_one(&mut **tx)
    .await
}

/// Candidate resources for a service (optionally restricted to one resource).
pub async fn candidate_resources(
    tx: &mut Transaction<'_, Postgres>,
    service_id: Uuid,
    resource_filter: Option<Uuid>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let rows: Vec<(Uuid,)> = match resource_filter {
        Some(rid) => {
            sqlx::query_as(
                "SELECT id FROM resources WHERE id = $1 AND $2 = ANY(service_ids) ORDER BY created_at, id",
            )
            .bind(rid)
            .bind(service_id)
            .fetch_all(&mut **tx)
            .await?
        }
        None => {
            sqlx::query_as(
                "SELECT id FROM resources WHERE $1 = ANY(service_ids) ORDER BY created_at, id",
            )
            .bind(service_id)
            .fetch_all(&mut **tx)
            .await?
        }
    };
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// Does the new appointment conflict with existing non-cancelled appointments (buffers included)?
pub async fn slot_conflicts(
    tx: &mut Transaction<'_, Postgres>,
    resource_id: Uuid,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    buffer_min: i32,
) -> Result<bool, sqlx::Error> {
    slot_conflicts_excl(tx, resource_id, start, end, buffer_min, None).await
}

/// Same as [`slot_conflicts`], optionally ignoring one appointment (used when rescheduling).
pub async fn slot_conflicts_excl(
    tx: &mut Transaction<'_, Postgres>,
    resource_id: Uuid,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    buffer_min: i32,
    exclude_id: Option<Uuid>,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS ( \
            SELECT 1 FROM appointments a JOIN services s ON s.id = a.service_id \
            WHERE a.resource_id = $1 AND a.status <> 'cancelled' \
              AND ($5::uuid IS NULL OR a.id <> $5) \
              AND lower(a.slot) < $3::timestamptz + make_interval(mins => $4) \
              AND upper(a.slot) + make_interval(mins => s.buffer_min) > $2::timestamptz \
        )",
    )
    .bind(resource_id)
    .bind(start)
    .bind(end)
    .bind(buffer_min)
    .bind(exclude_id)
    .fetch_one(&mut **tx)
    .await
}

/// Compute slots for a single day (all matching resources, each marked available/unavailable).
pub async fn compute_availability(
    tx: &mut Transaction<'_, Postgres>,
    service: &Service,
    resource_filter: Option<Uuid>,
    date: NaiveDate,
    now: DateTime<Utc>,
) -> Result<AvailabilityResponse, ApiError> {
    let resources = candidate_resources(tx, service.id, resource_filter)
        .await
        .map_err(ApiError::from)?;

    let day_start = tehran_day_start(date);
    let day_end = tehran_day_start(date + Duration::days(1));
    let weekday = i16::from(weekday_index(date));
    let duration = Duration::minutes(i64::from(service.duration_min));
    let mut slots: Vec<Slot> = Vec::new();

    for resource_id in resources {
        let hours: Vec<(NaiveTime, NaiveTime, bool)> = sqlx::query_as(
            "SELECT start_local, end_local, is_closed FROM business_hours \
             WHERE resource_id = $1 AND weekday = $2 ORDER BY start_local, end_local",
        )
        .bind(resource_id)
        .bind(weekday)
        .fetch_all(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        let appointments: Vec<(DateTime<Utc>, DateTime<Utc>, i32)> = sqlx::query_as(
            "SELECT lower(a.slot), upper(a.slot), s.buffer_min \
             FROM appointments a JOIN services s ON s.id = a.service_id \
             WHERE a.resource_id = $1 AND a.status <> 'cancelled' \
               AND a.slot && tstzrange($2, $3, '[)')",
        )
        .bind(resource_id)
        .bind(day_start)
        .bind(day_end)
        .fetch_all(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        for (start_local, end_local, is_closed) in hours {
            if is_closed {
                continue;
            }
            let range_start = local_to_utc(date, start_local);
            let range_end = local_to_utc(date, end_local);
            let mut cursor = range_start;
            while cursor + duration <= range_end {
                let slot_end = cursor + duration;
                let in_past = cursor <= now;
                let conflict = appointments.iter().any(|(a_start, a_end, a_buf)| {
                    slot_overlaps(
                        cursor,
                        slot_end,
                        service.buffer_min,
                        *a_start,
                        *a_end,
                        *a_buf,
                    )
                });
                slots.push(Slot {
                    start_at: cursor,
                    end_at: slot_end,
                    resource_id,
                    available: !in_past && !conflict,
                });
                cursor += duration;
            }
        }
    }

    slots.sort_by(|a, b| {
        a.start_at
            .cmp(&b.start_at)
            .then_with(|| a.resource_id.cmp(&b.resource_id))
    });

    Ok(AvailabilityResponse {
        date: date.format("%Y-%m-%d").to_string(),
        jalali_date: format_jalali_iso(date),
        slots,
    })
}

/// Find the first resource (in creation order) that is open and free for `[start, end]`.
pub async fn pick_resource(
    tx: &mut Transaction<'_, Postgres>,
    service: &Service,
    resource_filter: Option<Uuid>,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<Option<Uuid>, sqlx::Error> {
    let resources = candidate_resources(tx, service.id, resource_filter).await?;
    for resource_id in resources {
        if !within_business_hours(tx, resource_id, start, end).await? {
            continue;
        }
        if slot_conflicts(tx, resource_id, start, end, service.buffer_min).await? {
            continue;
        }
        return Ok(Some(resource_id));
    }
    Ok(None)
}

/// Next `count` available slots starting at `from` (searches up to 14 days).
pub async fn next_available_slots(
    pool: &PgPool,
    tenant_id: Uuid,
    service_id: Uuid,
    resource_filter: Option<Uuid>,
    from: DateTime<Utc>,
    count: usize,
) -> Result<Vec<Slot>, ApiError> {
    let mut tx = db::begin_tenant(pool, tenant_id).await?;
    let service = load_service(&mut tx, service_id)
        .await?
        .ok_or_else(|| ApiError::validation("خدمت یافت نشد"))?;
    let now = chrono::Utc::now();
    let start_date = local_date_of(from);
    let mut found = Vec::new();
    for offset in 0..ALTERNATIVE_SEARCH_DAYS {
        let date = start_date + Duration::days(offset);
        let resp = compute_availability(&mut tx, &service, resource_filter, date, now).await?;
        for slot in resp.slots {
            if slot.available && slot.start_at >= from {
                found.push(slot);
                if found.len() >= count {
                    return Ok(found);
                }
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hhmm_strictly() {
        assert_eq!(parse_hhmm("09:30"), NaiveTime::from_hms_opt(9, 30, 0));
        assert_eq!(parse_hhmm("23:59"), NaiveTime::from_hms_opt(23, 59, 0));
        assert_eq!(parse_hhmm("24:00"), None);
        assert_eq!(parse_hhmm("9:30"), None);
        assert_eq!(parse_hhmm("09:3a"), None);
        assert_eq!(parse_hhmm(""), None);
    }

    #[test]
    fn converts_tehran_time() {
        // 10:00 Tehran = 06:30 UTC (UTC+03:30, no DST since 2022)
        let utc = local_to_utc(
            NaiveDate::from_ymd_opt(2026, 12, 28).unwrap(),
            NaiveTime::from_hms_opt(10, 0, 0).unwrap(),
        );
        assert_eq!(utc, Utc.with_ymd_and_hms(2026, 12, 28, 6, 30, 0).unwrap());
        assert_eq!(local_hhmm(utc), "10:00");
        assert_eq!(
            local_date_of(utc),
            NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()
        );
    }

    #[test]
    fn buffer_overlap_detection() {
        let t = |h: u32, m: u32| Utc.with_ymd_and_hms(2026, 12, 28, h, m, 0).unwrap();
        // existing 10:00-10:30 with 15m buffer occupies until 10:45
        assert!(slot_overlaps(
            t(10, 30),
            t(11, 0),
            0,
            t(10, 0),
            t(10, 30),
            15
        ));
        assert!(!slot_overlaps(
            t(10, 45),
            t(11, 15),
            0,
            t(10, 0),
            t(10, 30),
            15
        ));
        // new service buffer also blocks adjacency
        assert!(slot_overlaps(
            t(9, 30),
            t(10, 0),
            15,
            t(10, 0),
            t(10, 30),
            0
        ));
        assert!(!slot_overlaps(
            t(9, 30),
            t(10, 0),
            0,
            t(10, 0),
            t(10, 30),
            0
        ));
    }

    #[test]
    fn day_start_in_tehran() {
        // 2027-01-02 00:00 Tehran = 2027-01-01 20:30 UTC
        let s = tehran_day_start(NaiveDate::from_ymd_opt(2027, 1, 2).unwrap());
        assert_eq!(s, Utc.with_ymd_and_hms(2027, 1, 1, 20, 30, 0).unwrap());
    }
}
