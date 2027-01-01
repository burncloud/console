//! Account statements follow billing-postgres settlement order. The first held debit is the
//! charge only if there are more such debits than refunds. An open or released hold never
//! contributes. The account and request together identify the usage record.
//! Pagination anchors use the same visibility predicates as the page that
//! emitted them. Refunds and hidden debits cannot serve as anchors.
use crate::{ApiError, ApiResult};
use serde_json::json;
use sqlx::{PgPool, Row};
use std::collections::BTreeMap;

use super::invalid;

const CHARGES: &str = "
    SELECT e.id,e.at,e.reference,e.amount,e.basis_id,'charge'::text AS kind
    FROM holds h JOIN entries e
      ON e.account_id=h.account AND e.reference=h.request AND e.entry_key=h.hold_key
         AND e.reference_kind='request' AND e.account_kind='held' AND e.direction='debit'
    JOIN LATERAL (
      SELECT MIN(d.id) FILTER (WHERE d.account_kind='held' AND d.direction='debit') AS first_debit,
        COUNT(*) FILTER (WHERE d.account_kind='held' AND d.direction='debit') AS debits,
        COUNT(*) FILTER (WHERE d.account_kind='available' AND d.direction='credit') AS refunds
      FROM entries d WHERE d.account_id=h.account AND d.reference_kind='request'
        AND d.reference=h.request AND d.entry_key=h.hold_key
    ) s ON TRUE
    WHERE h.account=$1 AND h.state='settled' AND e.currency='usd'
      AND e.at >= $2 AND e.at < $3 AND e.id=s.first_debit AND s.debits>s.refunds
      AND ($4::text IS NULL OR h.request=$4)";

const CREDITS: &str = "
    SELECT id,at,reference,amount,NULL::bigint AS basis_id,'credit'::text AS kind
    FROM entries
    WHERE account_id=$1 AND account_kind='available' AND reference_kind='credit'
      AND direction='credit' AND currency='usd' AND at >= $2 AND at < $3 AND $4::text IS NULL";

pub(super) async fn balance(db: &PgPool, account: &str) -> ApiResult {
    let row = sqlx::query(
        "SELECT available,held,deposited FROM balances WHERE account=$1 AND currency='usd'",
    )
    .bind(account)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| ApiError::new(404, "not_opened"))?;
    Ok(json!({
        "available":row.try_get::<i64,_>("available")?.to_string(),
        "held":row.try_get::<i64,_>("held")?.to_string(),
        "deposited":row.try_get::<i64,_>("deposited")?.to_string()
    }))
}

struct Window<'a> {
    since: i64,
    until: i64,
    limit: u16,
    cursor: Option<(i64, i64)>,
    kind: &'a str,
    request_id: Option<String>,
}

fn request_id(raw: &str) -> Result<String, ApiError> {
    if raw.is_empty() || raw.len() > 255 * 3 {
        return Err(invalid());
    }
    let mut bytes = raw.bytes();
    let mut id = String::new();
    while let Some(byte) = bytes.next() {
        let decoded = if byte == b'%' {
            let mut nibble = || {
                bytes
                    .next()
                    .and_then(|b| char::from(b).to_digit(16))
                    .ok_or_else(invalid)
            };
            u8::try_from(nibble()? * 16 + nibble()?).map_err(|_| invalid())?
        } else {
            byte
        };
        if !decoded.is_ascii_graphic() || id.len() == 255 {
            return Err(invalid());
        }
        id.push(char::from(decoded));
    }
    Ok(id)
}

fn number(raw: &str) -> Result<i64, ApiError> {
    if raw.bytes().all(|b| b.is_ascii_digit()) {
        raw.parse().map_err(|_| invalid())
    } else {
        Err(invalid())
    }
}

fn cursor(raw: &str) -> Result<(i64, i64), ApiError> {
    let (at, id) = raw.split_once('.').ok_or_else(invalid)?;
    let id = number(id)?;
    if id == 0 {
        return Err(invalid());
    }
    Ok((number(at)?, id))
}

fn window(query: &str, ledger: bool) -> Result<Window<'_>, ApiError> {
    if query.len() > 1024 {
        return Err(invalid());
    }
    let mut params = BTreeMap::new();
    for pair in query.split('&').filter(|_| !query.is_empty()) {
        let (key, value) = pair.split_once('=').ok_or_else(invalid)?;
        if params.insert(key, value).is_some() {
            return Err(invalid());
        }
    }
    let since = params.remove("since").map(number).transpose()?.unwrap_or(0);
    let until = params
        .remove("until")
        .map(number)
        .transpose()?
        .unwrap_or(i64::MAX);
    let request_id = params.remove("request_id").map(request_id).transpose()?;
    if since >= until
        || (!ledger && !params.is_empty())
        || (query.len() > 512 && request_id.is_none())
    {
        return Err(invalid());
    }
    let limit = number(params.remove("limit").unwrap_or("10"))?;
    let limit = u16::try_from(limit).map_err(|_| invalid())?;
    let cursor = params.remove("cursor").map(cursor).transpose()?;
    let kind = params.remove("kind").unwrap_or("all");
    if !matches!(kind, "credit" | "charge" | "all")
        || (request_id.is_some() && kind == "credit")
        || !(1..=200).contains(&limit)
        || !params.is_empty()
    {
        return Err(invalid());
    }
    Ok(Window {
        since,
        until,
        limit,
        cursor,
        kind,
        request_id,
    })
}

pub(super) async fn usage(db: &PgPool, account: &str, query: &str) -> ApiResult {
    let range = window(query, false)?;
    let sql = format!(
        "SELECT COALESCE(SUM(c.amount),0)::text AS amount, COUNT(*) AS requests,
            COUNT(*) FILTER (WHERE u.request IS NULL) AS unknown_requests,
            COUNT(*) FILTER (WHERE u.request IS NOT NULL AND EXISTS (
                SELECT FROM relay_attempts a JOIN relay_bpe_estimates e USING(trace)
                WHERE a.account=$1 AND a.request=c.reference
            )) AS estimated_requests,
            COALESCE(SUM(u.input_tokens),0)::text AS input_tokens,
            COALESCE(SUM(u.cached_input_tokens),0)::text AS cached_input_tokens,
            COALESCE(SUM(u.output_tokens),0)::text AS output_tokens
         FROM ({CHARGES}) c
         LEFT JOIN relay_console_usage u ON u.account=$1 AND u.request=c.reference"
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(account)
        .bind(range.since)
        .bind(range.until)
        .bind(range.request_id.as_deref())
        .fetch_one(db)
        .await?;
    Ok(json!({
        "amount":row.try_get::<&str,_>("amount")?,
        "requests":row.try_get::<i64,_>("requests")?,
        "estimated_requests":row.try_get::<i64,_>("estimated_requests")?,
        "unknown_requests":row.try_get::<i64,_>("unknown_requests")?,
        "input_tokens":row.try_get::<&str,_>("input_tokens")?,
        "cached_input_tokens":row.try_get::<&str,_>("cached_input_tokens")?,
        "output_tokens":row.try_get::<&str,_>("output_tokens")?
    }))
}

fn basis(row: &sqlx::postgres::PgRow) -> ApiResult {
    let Some(input) = row.try_get::<Option<i64>, _>("selling_input")? else {
        return Ok(serde_json::Value::Null);
    };
    let cached: i64 = row.try_get("selling_cached_input")?;
    let effective = if cached == 0 { input } else { cached };
    Ok(json!({
        "channel":row.try_get::<&str,_>("channel")?,
        "version":row.try_get::<&str,_>("price_version")?,
        "input":input.to_string(),
        "cached_input":effective.to_string(),
        "cached_fallback":cached==0,
        "output":row.try_get::<i64,_>("selling_output")?.to_string(),
        "at":row.try_get::<i64,_>("basis_at")?,
        "customer_type":row.try_get::<&str,_>("customer")?
    }))
}

pub(super) async fn ledger(db: &PgPool, account: &str, query: &str) -> ApiResult {
    let range = window(query, true)?;
    let visible = format!("{CHARGES} UNION ALL {CREDITS}");
    if let Some((at, id)) = range.cursor {
        let check = format!(
            "SELECT EXISTS (
                SELECT 1 FROM ({visible}) t
                WHERE at=$5 AND id=$6 AND ($7='all' OR kind=$7)
             )"
        );
        let found: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(check))
            .bind(account)
            .bind(range.since)
            .bind(range.until)
            .bind(range.request_id.as_deref())
            .bind(at)
            .bind(id)
            .bind(range.kind)
            .fetch_one(db)
            .await?;
        if !found {
            return Err(invalid());
        }
    }
    let sql = format!(
        "SELECT l.id,l.at,l.reference,l.amount,l.kind,b.model,b.channel,b.price_version,b.customer,b.at AS basis_at,
                b.selling_input,b.selling_cached_input,b.selling_output,
                CASE WHEN u.request IS NOT NULL THEN EXISTS(
                    SELECT FROM relay_attempts a JOIN relay_bpe_estimates e USING(trace)
                    WHERE a.account=$1 AND a.request=l.reference
                ) END AS estimated,
                u.input_tokens,u.cached_input_tokens,u.output_tokens
         FROM (
            SELECT * FROM ({visible}) t
            WHERE ($5::bigint IS NULL OR (at,id)<($5::bigint,$6::bigint))
              AND ($7='all' OR kind=$7)
            ORDER BY at DESC,id DESC LIMIT $8
         ) l
         LEFT JOIN settlement_bases b ON b.id=l.basis_id
           AND b.selling_input_currency='usd' AND b.selling_cached_input_currency='usd'
           AND b.selling_output_currency='usd'
         LEFT JOIN relay_console_usage u ON u.account=$1 AND u.request=l.reference AND l.kind='charge'
         ORDER BY l.at DESC,l.id DESC"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(account)
        .bind(range.since)
        .bind(range.until)
        .bind(range.request_id.as_deref())
        .bind(range.cursor.map(|(at, _)| at))
        .bind(range.cursor.map(|(_, id)| id))
        .bind(range.kind)
        .bind(i64::from(range.limit) + 1)
        .fetch_all(db)
        .await?;
    let size = usize::from(range.limit);
    let mut entries = Vec::with_capacity(size);
    let mut next = None;
    for row in rows.iter().take(size) {
        let at: i64 = row.try_get("at")?;
        let id: i64 = row.try_get("id")?;
        if rows.len() > size && entries.len() + 1 == size {
            next = Some(format!("{at}.{id}"));
        }
        let token = |name: &str| {
            row.try_get::<Option<i64>, _>(name)
                .map(|value| value.map(|count| count.to_string()))
        };
        let kind = row.try_get::<&str, _>("kind")?;
        let status = if kind == "credit" {
            "posted"
        } else {
            "settled"
        };
        entries.push(json!({
            "at":at, "kind":kind, "status":status, "basis":basis(row)?,
            "reference":row.try_get::<&str,_>("reference")?,
            "amount":row.try_get::<i64,_>("amount")?.to_string(),
            "model":row.try_get::<Option<&str>,_>("model")?,
            "estimated":row.try_get::<Option<bool>,_>("estimated")?,
            "input_tokens":token("input_tokens")?,
            "cached_input_tokens":token("cached_input_tokens")?,
            "output_tokens":token("output_tokens")?
        }));
    }
    Ok(json!({"entries":entries,"next_cursor":next}))
}

#[cfg(test)]
mod tests {
    use super::window;

    #[test]
    fn request_filter_decodes_once_and_rejects_ambiguous_queries() {
        for ledger in [false, true] {
            let filter = window("request_id=req%26a%3Db%2B%2520%23", ledger).unwrap();
            assert_eq!(filter.request_id.as_deref(), Some("req&a=b+%20#"));
            assert!(window(&format!("request_id={}", "%3F".repeat(255)), ledger).is_ok());
            for bad in [
                "",
                "%",
                "%2",
                "%zz",
                "%00",
                "%20",
                "%FF",
                "x&request_id=y",
                "x&kind=credit",
                "x&account=y",
            ] {
                assert!(window(&format!("request_id={bad}"), ledger).is_err());
            }
            assert!(window(&format!("request_id={}", "x".repeat(256)), ledger).is_err());
        }
    }

    #[test]
    fn accepts_a_literal_cursor_and_a_valid_window() {
        let Ok(values) = window(
            "kind=charge&cursor=105.17&limit=200&since=11&until=109",
            true,
        ) else {
            panic!("invalid window")
        };
        assert_eq!((values.since, values.until, values.limit), (11, 109, 200));
        assert_eq!(values.cursor, Some((105, 17)));
        assert_eq!(values.kind, "charge");
    }

    #[test]
    fn rejects_unknown_fields_duplicates_and_invalid_cursors() {
        for bad in [
            "account=another",
            "since=1&since=2",
            "since=2&until=2",
            "until=-1",
            "since=+2",
            "until=9223372036854775808",
            "kind=other",
            "limit=0",
            "limit=201",
            "limit=2.5",
            "cursor=1.0",
            "cursor=-1.2",
            "cursor=3.4.5",
            "cursor=1%2E2",
            "cursor=",
            "limit",
        ] {
            assert!(window(bad, true).is_err(), "{bad}");
        }
        for bad in ["kind=credit", "cursor=1.1", "limit=1"] {
            assert!(window(bad, false).is_err(), "{bad}");
        }
    }
}
