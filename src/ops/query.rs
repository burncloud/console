use super::{invalid, ApiError, ApiResult};
use serde_json::{json, Value};
use sqlx::PgPool;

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
