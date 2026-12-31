use super::{health, holds, invalid, ApiError, ApiResult, State};
use serde_json::{json, Value};
use sqlx::PgPool;

mod statistics;
mod trace;

const ACCOUNTS:&str="SELECT row_to_json(t)::text FROM (
    SELECT COALESCE(c.account,b.account) AS account, c.username, c.enabled, c.created_at,
           b.available::text, b.held::text, b.deposited::text, (b.account IS NULL) AS account_pending
      FROM (SELECT account,available,held,deposited FROM balances WHERE currency='usd') b
      FULL JOIN (SELECT account,username,enabled,created_at FROM console_accounts WHERE role='customer') c
        ON b.account=c.account
      ORDER BY c.created_at DESC NULLS LAST, account LIMIT 51 OFFSET $1
) t";

const KEYS:&str="SELECT row_to_json(t)::text FROM (
    SELECT k.account,k.key_id,k.prefix,k.status,k.created_at,l.rpm,l.period,l.spend_usd_nanos::text AS spend
      FROM api_keys k LEFT JOIN LATERAL (
        SELECT rpm,period,spend_usd_nanos FROM router_key_limits
         WHERE key_id=k.key_id ORDER BY revision DESC LIMIT 1
      ) l ON TRUE ORDER BY k.created_at DESC,k.key_id LIMIT 51 OFFSET $1
) t";

const CATALOG:&str="SELECT row_to_json(t)::text FROM (
    SELECT c.model,c.channel,c.status,c.max_output_tokens,c.updated_at,
           COALESCE(s.input_currency='USD' AND s.cached_input_currency='USD' AND s.output_currency='USD'
                    AND s.input_minor>0 AND s.output_minor>0 AND s.cached_input_minor BETWEEN 0 AND s.input_minor,
                    false) AS priced
      FROM catalog c LEFT JOIN LATERAL (
          SELECT input_currency,cached_input_currency,output_currency,input_minor,cached_input_minor,output_minor
            FROM selling_price_versions
           WHERE channel=c.channel AND model=c.model
             AND effective_at<=floor(EXTRACT(epoch FROM statement_timestamp())*1000)::bigint
           ORDER BY effective_at DESC LIMIT 1
      ) s ON TRUE ORDER BY c.model,c.channel LIMIT 51 OFFSET $1
) t";

const PRICES:&str="SELECT row_to_json(t)::text FROM (
    SELECT p.id,p.model,p.channel,v.input_currency currency,v.input_minor::text price_in,
           v.cached_input_minor::text cached,v.output_minor::text price_out,v.effective_at,true pending
      FROM pending_confirmations p
      JOIN selling_candidate_versions v ON p.channel=v.channel AND p.model=v.model AND p.candidate_at=v.effective_at
     WHERE NOT EXISTS(SELECT 1 FROM router_price_review_decisions d WHERE d.pending_id=p.id)
       AND NOT EXISTS(SELECT 1 FROM pending_auto_promotions a WHERE a.pending_id=p.id)
    UNION ALL
    (SELECT DISTINCT ON (model,channel) id,model,channel,input_currency,input_minor::text,
            cached_input_minor::text,output_minor::text,effective_at,false
       FROM selling_price_versions WHERE effective_at<=EXTRACT(epoch FROM now())*1000
       ORDER BY model,channel,effective_at DESC)
    ORDER BY pending DESC,model,channel,effective_at DESC LIMIT 51 OFFSET $1
) t";

const LEDGER: &str = "SELECT row_to_json(t)::text FROM (
    SELECT at,account_id AS account,account_kind,direction,amount::text,reference_kind,reference
      FROM entries WHERE account_id IS NOT NULL AND currency='usd'
      ORDER BY at DESC,id DESC LIMIT 51 OFFSET $1
) t";

const AUDIT:&str="SELECT row_to_json(t)::text FROM (
    SELECT at,account,role,action,target,status FROM console_audit ORDER BY id DESC LIMIT 51 OFFSET $1
) t";

fn page(query: &str) -> Result<i64, ApiError> {
    if query.is_empty() {
        return Ok(0);
    }
    let Some(value) = query.strip_prefix("page=") else {
        return Err(invalid());
    };
    value
        .parse::<u32>()
        .map(|n| i64::from(n) * 50)
        .map_err(|_| invalid())
}

fn parse(data: Vec<String>) -> Result<Vec<Value>, ApiError> {
    data.into_iter()
        .map(|r| serde_json::from_str(&r).map_err(|_| ApiError::new(500, "invalid_record")))
        .collect()
}

pub(super) async fn rows(db: &PgPool, sql: &'static str, name: &str, query: &str) -> ApiResult {
    let result = sqlx::query_scalar(sql)
        .bind(page(query)?)
        .fetch_all(db)
        .await?;
    let mut items = parse(result)?;
    let more = items.len() > 50;
    items.truncate(50);
    Ok(json!({(name):items,"more":more}))
}

pub(super) async fn read(state: &State, path: &str, query: &str) -> ApiResult {
    match path {
        "/accounts" => rows(&state.db, ACCOUNTS, "accounts", query).await,
        "/keys" => rows(&state.identity, KEYS, "keys", query).await,
        "/catalog" => rows(&state.db, CATALOG, "catalog", query).await,
        "/price-reviews" if query.is_empty() => state.admin("price-reviews", json!({})).await,
        "/prices" => rows(&state.db, PRICES, "prices", query).await,
        "/request-trace" => trace::read(&state.db, query).await,
        "/approval-balances" => {
            rows(&state.db, super::approval::BALANCES, "observations", query).await
        }
        "/ledger" => rows(&state.db, LEDGER, "ledger", query).await,
        "/audit" => rows(&state.db, AUDIT, "audit", query).await,
        "/stats" => statistics::read(&state.db, query).await,
        "/health" if query.is_empty() => Ok(health::observe(state).await),
        "/health/history" => rows(&state.db, health::HISTORY, "history", query).await,
        "/holds/waiting" => holds::waiting(state, query).await,
        "/holds" if query.is_empty() => holds::list(state).await,
        _ => Err(ApiError::new(404, "not_found")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn catalog_validates_latest_effective_price_instead_of_any_historical_usd_version() {
        let (db, _database) = crate::ops::isolated_pool().await;
        sqlx::raw_sql("CREATE TEMP TABLE catalog(model text,channel text,status text,max_output_tokens bigint,updated_at bigint);
            INSERT INTO catalog SELECT 'm',n::text,'listed',1024,1 FROM generate_series(1,9) n;
            CREATE TEMP TABLE selling_price_versions(model text,channel text,effective_at bigint,input_currency text,
               cached_input_currency text,output_currency text,input_minor bigint,cached_input_minor bigint,output_minor bigint);
            INSERT INTO selling_price_versions SELECT 'm',n::text,1,'USD','USD','USD',2,1,3 FROM generate_series(1,8) n;
            INSERT INTO selling_price_versions VALUES
              ('m','1',2,'CNY','USD','USD',2,1,3),('m','2',2,'USD','CNY','USD',2,1,3),
              ('m','3',2,'USD','USD','CNY',2,1,3),('m','4',2,'USD','USD','USD',0,0,3),
              ('m','5',2,'USD','USD','USD',2,3,3),('m','6',2,'USD','USD','USD',2,1,0),
              ('m','7',2,'USD','USD','USD',2,-1,3),('m','8',2,'USD','USD','USD',2,0,3),
              ('m','8',9223372036854775807,'CNY','CNY','CNY',2,0,3);")
              .execute(&db).await.unwrap();
        let page = read(&crate::test_state(db, true), "/catalog", "")
            .await
            .unwrap();
        let listings = page["catalog"].as_array().unwrap();
        assert_eq!(listings.len(), 9);
        for row in listings {
            assert_eq!(row["priced"], row["channel"] == "8");
        }
    }
}
