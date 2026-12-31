//! Read-only operations lookup. Return one bill plus its individual attempts,
//! never the full binding, headers, API keys, input or output.
use super::{invalid, ApiError, ApiResult, PgPool};

const TRACE: &str = "
SELECT json_build_object(
 'account',h.account,'request_id',h.request,'state',h.state,'frozen',h.amount::text,
 'charge_usd_nanos',e.amount::text,'price_version',b.price_version,
 'model',b.model,'channel',b.channel,
 'input_tokens',u.input_tokens::text,'cached_input_tokens',u.cached_input_tokens::text,
 'output_tokens',u.output_tokens::text,
 'selling_input',b.selling_input::text,'selling_output',b.selling_output::text,
 'cost_input',b.cost_input::text,'cost_output',b.cost_output::text,
 'cost_usd_nanos',CASE WHEN h.state='settled'
      AND u.cached_input_tokens=0 AND u.input_tokens>0 AND u.output_tokens>0
      AND b.cost_input_currency='usd' AND b.cost_output_currency='usd'
      AND attempts.total=1 AND attempts.verified=1
      THEN ((u.input_tokens::numeric*b.cost_input+u.output_tokens::numeric*b.cost_output)/1000000)::text END,
 'attempts',coalesce(attempts.items,'[]'::json))::text
 FROM holds h
 LEFT JOIN LATERAL (
   SELECT x.basis_id,x.amount FROM entries x
    WHERE h.state='settled' AND x.account_id=h.account AND x.reference=h.request
    AND x.entry_key=h.hold_key AND x.reference_kind='request'
    AND x.direction='debit' AND x.account_kind='held' AND x.currency='usd'
    AND (SELECT count(*) FILTER (WHERE d.account_kind='held' AND d.direction='debit')
              > count(*) FILTER (WHERE d.account_kind='available' AND d.direction='credit')
         FROM entries d WHERE d.account_id=h.account AND d.reference_kind='request'
          AND d.reference=h.request AND d.entry_key=h.hold_key)
    ORDER BY x.id LIMIT 1
 ) e ON TRUE
 LEFT JOIN settlement_bases b ON b.id=e.basis_id
 LEFT JOIN relay_console_usage u ON u.account=h.account AND u.request=h.request
 LEFT JOIN LATERAL (
    SELECT json_agg(json_build_object(
       'trace',a.trace,'status',r.status,'at',a.registered_ms,'channel',a.channel,
       'node',a.local_binding#>>'{identity,node}','gpu',a.local_binding#>>'{identity,gpu}',
       'region',a.local_binding#>>'{identity,region}','sha256',a.local_binding#>>'{identity,sha256}',
       'revision',a.local_binding#>>'{identity,revision}','probe',a.local_probe
    ) ORDER BY a.ordinal) AS items, count(*) AS total,
    count(*) FILTER (WHERE a.local_probe IS NOT NULL AND r.status=200
           AND a.channel=b.channel AND a.local_binding->>'model'=b.model) AS verified
    FROM relay_attempts a LEFT JOIN relay_attempt_responses r ON r.trace=a.trace
    WHERE a.account=h.account AND a.request=h.request
 ) attempts ON TRUE
 WHERE h.account=$1 AND h.request=$2";

pub(super) async fn read(db: &PgPool, query: &str) -> ApiResult {
    let (account, request) = query
        .strip_prefix("account=")
        .and_then(|v| v.split_once("&request_id="))
        .ok_or_else(invalid)?;
    if !account.strip_prefix("u_").is_some_and(|id| {
        id.len() == 32
            && id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }) || !crate::inference::requests::valid(request)
    {
        return Err(invalid());
    }
    let raw: String = sqlx::query_scalar(TRACE)
        .bind(account)
        .bind(request)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| ApiError::new(404, "request_not_found"))?;
    serde_json::from_str(&raw).map_err(|_| ApiError::new(500, "invalid_record"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn exact_owner_single_attempt_and_no_private_binding() {
        let (db, _database) = crate::ops::isolated_pool().await;
        sqlx::raw_sql(crate::test_database::TRACE_FIXTURE)
            .execute(&db)
            .await
            .unwrap();
        let query = format!(
            "account=u_{}&request_id=bc_{}",
            "a".repeat(32),
            "k".repeat(43)
        );
        let item = read(&db, &query).await.unwrap();
        assert_eq!(item["charge_usd_nanos"], "200000");
        assert_eq!(
            item["cost_usd_nanos"].as_str().unwrap().split('.').next(),
            Some("160000")
        );
        assert_eq!(item["attempts"].as_array().unwrap().len(), 1);
        assert_eq!(item["attempts"][0]["gpu"], "G1");
        assert!(!item.to_string().contains("do-not-export"));
        assert_eq!(
            read(&db, &query.replace(&"a".repeat(32), &"b".repeat(32)))
                .await
                .unwrap_err()
                .status,
            404
        );
        assert_eq!(
            read(&db, &format!("{query}&extra=yes"))
                .await
                .unwrap_err()
                .status,
            422
        );
        sqlx::query(
            "INSERT INTO relay_attempts SELECT account,request,2,9,2,'local',NULL,NULL FROM holds",
        )
        .execute(&db)
        .await
        .unwrap();
        let ambiguous = read(&db, &query).await.unwrap();
        assert_eq!(ambiguous["cost_usd_nanos"], json!(null));
        assert_eq!(ambiguous["attempts"].as_array().unwrap().len(), 2);
    }
}
