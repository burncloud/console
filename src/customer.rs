//! Customer-only endpoints. The authenticated session supplies the account for every operation.
pub(crate) mod deploy;
mod statement;

use crate::{Actor, ApiError, ApiResult, State};
use serde::Deserialize;
use serde_json::json;
use sqlx::Row;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Confirmation {
    key_id: String,
    prefix: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Setting {
    customer_type: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

fn invalid() -> ApiError {
    ApiError::new(400, "invalid_request")
}

fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, ApiError> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(invalid());
    }
    serde_json::from_slice(body).map_err(|_| invalid())
}

pub(crate) async fn dispatch(
    state: &State,
    actor: &Actor,
    method: &str,
    path: &str,
    query: &str,
    body: &[u8],
) -> ApiResult {
    if state.ops || actor.role != "customer" {
        return Err(ApiError::new(403, "forbidden"));
    }
    if (method == "GET" && !body.is_empty())
        || (!query.is_empty()
            && !matches!(
                (method, path),
                ("GET", "/usage" | "/ledger" | "/keys" | "/payments")
            ))
    {
        return Err(invalid());
    }
    let account = &actor.account;
    match (method, path) {
        ("GET", "/deployments") => deploy::list(&state.db, account).await,
        ("POST", "/deployments/confirm") => deploy::confirm(&state.db, account, body).await,
        ("POST", "/play") => crate::inference::play(state, account, body).await,
        ("GET", "/balance") => statement::balance(&state.db, account).await,
        ("POST", "/payments") => crate::stripe::create(state, account, body).await,
        ("GET", "/payments") => crate::stripe::status(state, account, query).await,
        ("GET", "/usage") => statement::usage(&state.db, account, query).await,
        ("GET", "/ledger") => statement::ledger(&state.db, account, query).await,
        ("GET", "/prices") => prices(&state.db, account, &state.identity).await,
        ("GET", "/keys") => list_keys(&state.identity, account, query).await,
        ("POST", "/keys") => {
            parse::<Empty>(body)?;
            issue(state, account).await
        }
        ("POST", "/keys/revoke" | "/keys/disable") => {
            deactivate(state, account, parse(body)?, path == "/keys/revoke").await
        }
        ("GET" | "PUT", "/settings/customer-type") => {
            let (route, request) = if method == "PUT" {
                let setting: Setting = parse(body)?;
                let customer_type = setting.customer_type.as_str();
                if !matches!(customer_type, "cheapest" | "stable" | "quality") {
                    return Err(invalid());
                }
                (
                    "accounts/customer-type",
                    json!({"account":account,"customer_type":customer_type}),
                )
            } else {
                ("accounts/customer-type/lookup", json!({"account":account}))
            };
            let result = state.admin(route, request).await?;
            Ok(json!({"customer_type": result["customer_type"]}))
        }
        _ => Err(ApiError::new(404, "not_found")),
    }
}

async fn list_keys(identity: &sqlx::PgPool, account: &str, query: &str) -> ApiResult {
    let page = if query.is_empty() {
        0
    } else {
        query
            .strip_prefix("page=")
            .filter(|p| p.bytes().all(|b| b.is_ascii_digit()))
            .ok_or_else(invalid)?
            .parse::<u32>()
            .map_err(|_| invalid())?
    };
    let rows = sqlx::query(
        "SELECT key_id, prefix, status, created_at FROM api_keys
         WHERE account=$1 ORDER BY created_at DESC, key_id DESC LIMIT 51 OFFSET $2",
    )
    .bind(account)
    .bind(i64::from(page) * 50)
    .fetch_all(identity)
    .await?;
    let mut keys = Vec::with_capacity(rows.len());
    let has_next = rows.len() > 50;
    for row in rows.into_iter().take(50) {
        keys.push(json!({
            "key_id":row.try_get::<&str,_>("key_id")?,
            "prefix":row.try_get::<&str,_>("prefix")?,
            "status":row.try_get::<&str,_>("status")?,
            "created_at":row.try_get::<i64,_>("created_at")?
        }));
    }
    Ok(json!({"keys":keys,"has_next":has_next}))
}

async fn issue(state: &State, account: &str) -> ApiResult {
    let mut tx = state.db.begin().await?;
    let enabled = sqlx::query_scalar::<_, bool>(
        "SELECT enabled FROM console_accounts WHERE role='customer' AND account=$1 FOR UPDATE",
    )
    .bind(account)
    .fetch_optional(&mut *tx)
    .await?;
    if enabled != Some(true) {
        return Err(ApiError::new(403, "forbidden"));
    }
    let issued = state.admin("keys", json!({"account":account})).await?;
    tx.commit().await?;
    Ok(json!({"key_id":issued["key_id"],"prefix":issued["prefix"],"plaintext":issued["plaintext"]}))
}

impl Confirmation {
    fn valid(&self) -> bool {
        self.key_id.len() == 32
            && self
                .key_id
                .bytes()
                .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase())
            && self.prefix.len() == 8
            && self.key_id.starts_with(&self.prefix)
    }
}

async fn deactivate(state: &State, account: &str, key: Confirmation, revoke: bool) -> ApiResult {
    if !key.valid() {
        return Err(invalid());
    }
    let owns = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM api_keys WHERE account=$1 AND key_id=$2 AND prefix=$3)",
    )
    .bind(account)
    .bind(&key.key_id)
    .bind(&key.prefix)
    .fetch_one(&state.identity)
    .await?;
    if !owns {
        return Err(ApiError::new(404, "unknown_key"));
    }
    let (route, status) = if revoke {
        ("keys/revoke", "revoked")
    } else {
        ("keys/disable", "disabled")
    };
    state.admin(route, json!({"key_id":key.key_id})).await?;
    Ok(json!({"status":status}))
}

pub(super) async fn public_catalog(db: &sqlx::PgPool) -> ApiResult {
    site_catalog(db, None).await
}

pub(super) async fn site_catalog(
    db: &sqlx::PgPool,
    customer: Option<(&str, &sqlx::PgPool)>,
) -> ApiResult {
    let value = quotes(db, customer, true).await?;
    let mut rows = Vec::new();
    for row in value["prices"].as_array().ok_or_else(invalid)? {
        let mut public = json!({"model":row["model"],"input":row["input"],"cached_input":row["cached_input"],"output":row["output"]});
        if let Some(region) = row.get("processing_region") {
            public["processing_region"] = region.clone();
        }
        rows.push(public);
    }
    Ok(json!({"prices":rows}))
}

async fn prices(db: &sqlx::PgPool, account: &str, identity: &sqlx::PgPool) -> ApiResult {
    quotes(db, Some((account, identity)), false).await
}

async fn has_prepaid_policy(
    db: &sqlx::PgPool,
    account: &str,
    identity: &sqlx::PgPool,
) -> Result<bool, sqlx::Error> {
    let scopes: Vec<String> = sqlx::query_scalar(
        "SELECT k.scope_key FROM relay_prepaid_limits c
         JOIN relay_prepaid_limits k USING(account)
         WHERE c.account=$1 AND c.scope_key='' AND k.scope_key<>''",
    )
    .bind(account)
    .fetch_all(db)
    .await?;
    if scopes.iter().any(|scope| scope == "*") {
        return Ok(true);
    }
    if scopes.is_empty() {
        return Ok(false);
    }
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM api_keys
            WHERE account=$1 AND status='active' AND key_id=ANY($2::text[]))",
    )
    .bind(account)
    .bind(scopes)
    .fetch_one(identity)
    .await
}

async fn quotes(
    db: &sqlx::PgPool,
    customer: Option<(&str, &sqlx::PgPool)>,
    show_region: bool,
) -> ApiResult {
    let (local, ready): (bool, bool) = sqlx::query_as(
        "SELECT to_regclass('relay_local_grants') IS NOT NULL,
         to_regclass('relay_local_ready') IS NOT NULL AND to_regclass('relay_local_customers') IS NOT NULL
         AND to_regclass('relay_prepaid_limits') IS NOT NULL",
    )
        .fetch_one(db)
        .await?;
    let eligible = match (local, ready, customer) {
        (true, true, None) => true,
        (true, true, Some((account, identity))) => {
            has_prepaid_policy(db, account, identity).await?
        }
        _ => false,
    };
    let account = customer.map(|(account, _)| account);
    let (join, region, visible) = if eligible {
        ("LEFT JOIN relay_local_grants g ON g.model=c.model",
        "g.binding#>>'{identity,region}'",
        "(g.model IS NULL OR (
            NOT g.revoked AND isfinite(g.expires_at) AND g.expires_at>statement_timestamp()
            AND g.binding->>'model'=c.model AND g.binding->>'channel'=c.channel
            AND EXISTS (SELECT FROM relay_local_ready h WHERE h.model=g.model AND h.binding=g.binding)
            AND g.binding#>>'{identity,region}' ~ '^[A-Za-z0-9_.:-]{1,128}$'
            AND (NOT EXISTS(SELECT FROM catalog_feed_channels f WHERE f.channel=c.channel)
              OR EXISTS(SELECT FROM catalog_feed_names n WHERE n.channel=c.channel AND n.model=c.model
                         AND n.upstream=g.binding->>'alias'))
            AND ($1::text IS NULL OR EXISTS(
                SELECT FROM relay_local_customers a WHERE a.model=c.model AND a.account=$1
                AND NOT a.revoked AND a.expires_at>statement_timestamp()
                AND a.revision::text=g.binding#>>'{identity,revision}'))
        ))")
    } else if local {
        (
            "LEFT JOIN relay_local_grants g ON g.model=c.model",
            "NULL::text",
            "g.model IS NULL AND ($1::text IS NULL OR $1<>'')",
        )
    } else {
        ("", "NULL::text", "($1::text IS NULL OR $1<>'')")
    };
    let sql=format!(
        "SELECT c.model, c.channel, p.input_minor, p.cached_input_minor, p.output_minor, p.effective_at,
                {region} AS processing_region
         FROM catalog c {join} JOIN LATERAL (
           SELECT input_minor, cached_input_minor, output_minor, effective_at, input_currency, cached_input_currency, output_currency
           FROM selling_price_versions
           WHERE model=c.model AND channel=c.channel
             AND effective_at<=FLOOR(EXTRACT(EPOCH FROM statement_timestamp())*1000)::bigint
           ORDER BY effective_at DESC LIMIT 1
         ) p ON TRUE
         WHERE {visible} AND c.status='listed' AND (NOT EXISTS(SELECT FROM catalog_feed_channels f WHERE f.channel=c.channel)
           OR EXISTS(SELECT FROM catalog_feed_names n WHERE n.channel=c.channel AND n.model=c.model))
           AND p.input_currency='USD' AND p.cached_input_currency='USD' AND p.output_currency='USD'
           AND p.cached_input_minor>=0 AND p.input_minor>0 AND p.output_minor>0 AND p.cached_input_minor<=p.input_minor
         ORDER BY c.model,c.channel"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(account)
        .fetch_all(db)
        .await?;
    let mut prices = Vec::with_capacity(rows.len());
    for row in rows {
        let input: i64 = row.try_get("input_minor")?;
        let cached: i64 = row.try_get("cached_input_minor")?;
        let effective = if cached == 0 { input } else { cached };
        let mut quote = json!({
            "model":row.try_get::<&str,_>("model")?,
            "channel":row.try_get::<&str,_>("channel")?,
            "input":input.to_string(),
            "cached_input":effective.to_string(),
            "cached_fallback":cached==0,
            "output":row.try_get::<i64,_>("output_minor")?.to_string(),
            "effective_at":row.try_get::<i64,_>("effective_at")?
        });
        if show_region {
            if let Some(region) = row.try_get::<Option<&str>, _>("processing_region")? {
                quote["processing_region"] = json!(region);
            }
        }
        prices.push(quote);
    }
    Ok(json!({"prices":prices}))
}

#[cfg(test)]
mod tests;
