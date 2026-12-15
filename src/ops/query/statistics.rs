//! One database snapshot. Request cohorts use first dispatch time and the final
//! channel. Channel activity uses individual sample time. Revenue uses posting time.
use super::{invalid, page, ApiError, ApiResult, PgPool};

const REPORT: &str = r"
WITH bounds AS (
  SELECT at-$1::bigint*86400000 AS start_ms,at AS end_ms FROM
    (SELECT floor(extract(epoch FROM statement_timestamp())*1000)::bigint AS at) clock
), cohort AS (
  SELECT f.account,f.request,f.channel,f.trace,f.quote::jsonb->>'model' AS model
  FROM relay_attempts a CROSS JOIN bounds t
  JOIN LATERAL (
    SELECT account,request,channel,trace,quote FROM relay_attempts z
     WHERE z.account=a.account AND z.request=a.request
     ORDER BY ordinal DESC LIMIT 1
  ) f ON true
  WHERE a.registered_ms>=t.start_ms AND a.registered_ms<t.end_ms
    AND ($3::text IS NULL OR a.account=$3)
    AND NOT EXISTS (SELECT FROM relay_attempts p WHERE p.account=a.account
                    AND p.request=a.request AND p.ordinal<a.ordinal)
    AND ($4::text IS NULL OR f.channel=$4)
    AND ($5::text IS NULL OR f.quote::jsonb->>'model'=$5)
), logical AS (
  SELECT count(*) AS requests, count(*) FILTER (WHERE h.state='settled') AS settled,
         count(*) FILTER (WHERE m.counted AND NOT m.failed) AS successes,
         count(*) FILTER (WHERE m.attempt_trace IS NULL) AS unobserved
    FROM cohort f JOIN holds h USING(account,request)
    LEFT JOIN router_channel_metric_samples m
      ON m.attempt_trace=f.trace AND m.channel=f.channel AND m.model=f.model
), activity AS (
  SELECT m.channel,m.model,count(*) FILTER (WHERE counted) AS attempts,
         count(*) FILTER (WHERE counted AND NOT failed) AS succeeded,
         count(*) FILTER (WHERE NOT counted) AS excluded
    FROM router_channel_metric_samples m CROSS JOIN bounds t
   WHERE m.recorded_at>=t.start_ms AND m.recorded_at<t.end_ms
     AND ($3::text IS NULL OR EXISTS(SELECT FROM relay_attempts a WHERE a.trace=m.attempt_trace
                        AND a.account=$3 AND a.channel=m.channel AND a.quote::jsonb->>'model'=m.model))
     AND ($4::text IS NULL OR m.channel=$4) AND ($5::text IS NULL OR m.model=$5)
   GROUP BY m.channel,m.model
), posted AS (
  SELECT h.account,b.model,b.channel,count(*) AS charges,sum(e.amount) AS total,
         count(u.request) AS metered,sum(u.input_tokens) AS uncached,
         sum(u.cached_input_tokens) AS cached,sum(u.output_tokens) AS output
    FROM holds h JOIN entries e ON e.account_kind='held' AND e.direction='debit'
      AND e.account_id=h.account AND e.reference_kind='request'
      AND e.reference=h.request AND e.entry_key=h.hold_key
    JOIN LATERAL (
      SELECT min(d.id) FILTER (WHERE d.account_kind='held' AND d.direction='debit') AS first_debit,
             count(*) FILTER (WHERE d.account_kind='held' AND d.direction='debit') AS debits,
             count(*) FILTER (WHERE d.account_kind='available' AND d.direction='credit') AS refunds
        FROM entries d WHERE d.account_id=h.account AND d.reference_kind='request'
         AND d.reference=h.request AND d.entry_key=h.hold_key
    ) s ON e.id=s.first_debit AND s.debits>s.refunds
    LEFT JOIN settlement_bases b ON b.id=e.basis_id
    LEFT JOIN relay_console_usage u ON u.account=h.account AND u.request=h.request
    CROSS JOIN bounds t
   WHERE h.state='settled' AND e.currency='usd' AND e.at>=t.start_ms AND e.at<t.end_ms
     AND ($3::text IS NULL OR h.account=$3)
     AND ($4::text IS NULL OR b.channel=$4) AND ($5::text IS NULL OR b.model=$5)
   GROUP BY h.account,b.model,b.channel
)
SELECT json_build_object(
  'since',t.start_ms,'until',t.end_ms,'requests',l.requests,'settled',l.settled,
  'successes',l.successes,'unobserved',l.unobserved,
  'success_bps',CASE WHEN l.unobserved=0 THEN
        round(l.successes::numeric*10000/nullif(l.requests,0))::int END,
  'totals',(SELECT json_build_object('charged',coalesce(sum(total),0)::text,
       'missing',coalesce(sum(charges-metered),0),'uncached',coalesce(sum(uncached),0)::text,
       'cached',coalesce(sum(cached),0)::text,'output',coalesce(sum(output),0)::text) FROM posted),
  'traffic',coalesce((SELECT json_agg(q ORDER BY channel,model) FROM (
    SELECT * FROM activity ORDER BY channel,model LIMIT 50 OFFSET $2::bigint
  ) q),'[]'::json),
  'revenue',coalesce((SELECT json_agg(q ORDER BY charged::numeric DESC,account,model,channel) FROM (
    SELECT account,model,channel,charges,total::text AS charged,metered,uncached::text,cached::text,output::text
    FROM posted ORDER BY total DESC,account,model,channel LIMIT 50 OFFSET $2
  ) q),'[]'::json),
  'more', EXISTS(SELECT FROM activity OFFSET ($2+50)) OR EXISTS(SELECT FROM posted OFFSET ($2+50))
)::text FROM logical l CROSS JOIN bounds t
";

#[derive(Debug, PartialEq)]
struct Filters<'a> {
    days: i64,
    offset: i64,
    account: Option<&'a str>,
    channel: Option<&'a str>,
    model: Option<&'a str>,
}

fn filters(query: &str) -> Result<Filters<'_>, ApiError> {
    let mut args = query.split('&');
    let days = match args.next() {
        Some("") if query.is_empty() => 1,
        Some("days=1") => 1,
        Some("days=7") => 7,
        Some("days=30") => 30,
        _ => return Err(invalid()),
    };
    let (mut offset, mut account, mut channel, mut model) = (None, None, None, None);
    for arg in args {
        let (key, value) = arg.split_once('=').ok_or_else(invalid)?;
        if value.is_empty()
            || value.len() > 256
            || !value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-/:".contains(&c))
        {
            return Err(invalid());
        }
        match key {
            "page" if offset.is_none() => offset = Some(page(arg)?),
            "account" if account.is_none() => account = Some(value),
            "channel" if channel.is_none() => channel = Some(value),
            "model" if model.is_none() => model = Some(value),
            _ => return Err(invalid()),
        }
    }
    Ok(Filters {
        days,
        offset: offset.unwrap_or(0),
        account,
        channel,
        model,
    })
}

pub(super) async fn read(db: &PgPool, query: &str) -> ApiResult {
    let f = filters(query)?;
    let raw: String = sqlx::query_scalar(REPORT)
        .bind(f.days)
        .bind(f.offset)
        .bind(f.account)
        .bind(f.channel)
        .bind(f.model)
        .fetch_one(db)
        .await?;
    serde_json::from_str(&raw).map_err(|_| ApiError::new(500, "invalid_record"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_and_offsets_are_bounded() {
        let query = "days=7&page=3&account=alpha&channel=one&model=org/id:1";
        assert_eq!(
            filters(query).unwrap(),
            Filters {
                days: 7,
                offset: 150,
                account: Some("alpha"),
                channel: Some("one"),
                model: Some("org/id:1")
            }
        );
        assert_eq!(filters("").unwrap().days, 1);
        for q in [
            "days=0",
            "days=31",
            "days=1&page=1&page=0",
            "days=7&page=-1",
            "days=1&account=",
            "days=1&model=m&model=m",
            "days=1&channel=x&unknown=1",
            "days=7&account=%20",
        ] {
            assert!(filters(q).is_err());
        }
    }

    #[tokio::test]
    async fn last_dispatch_is_distinct_from_settlement_and_traffic() {
        let (db, _database) = crate::ops::isolated_pool().await;
        sqlx::raw_sql(r#"
        CREATE TEMP TABLE holds(account text,request text,hold_key text,state text);
        CREATE TEMP TABLE relay_attempts(account text,request text,ordinal bigint,channel text,trace int,quote text,
            registered_ms bigint DEFAULT floor(extract(epoch FROM now())*1000)::bigint-1000);
        CREATE TEMP TABLE router_channel_metric_samples(attempt_trace int,channel text,model text,counted bool,failed bool,
            recorded_at bigint DEFAULT floor(extract(epoch FROM now())*1000)::bigint-500);
        CREATE TEMP TABLE entries(id int,account_kind text,direction text,account_id text,reference_kind text,reference text,
           entry_key text,amount bigint,basis_id int,currency text,at bigint DEFAULT floor(extract(epoch FROM now())*1000)::bigint-100);
        CREATE TEMP TABLE settlement_bases(id int,model text,channel text);
        CREATE TEMP TABLE relay_console_usage(account text,request text,input_tokens bigint,cached_input_tokens bigint,output_tokens bigint);
        INSERT INTO holds VALUES('alpha','same','h','open'),('beta','same','b','settled'),('alpha','bad','k','released');
        INSERT INTO relay_attempts VALUES
          ('alpha','same',1,'first',1,'{"model":"m"}'),('alpha','same',2,'end',2,'{"model":"m"}'),
          ('beta','same',3,'end',3,'{"model":"m"}'),('alpha','bad',4,'end',4,'{"model":"n"}');
        INSERT INTO router_channel_metric_samples VALUES (1,'first','m',true,true),(2,'end','m',true,false),
          (3,'end','m',true,true),(4,'end','n',false,false),(NULL,'end','m',true,false);
        INSERT INTO entries VALUES(1,'held','debit','beta','request','same','b',53,9,'usd');
        INSERT INTO settlement_bases VALUES(9,'m','end');
        INSERT INTO relay_console_usage VALUES('beta','same',1,2,3);
        "#).execute(&db).await.unwrap();
        let all = read(&db, "").await.unwrap();
        assert_eq!(all["requests"], 3);
        assert_eq!(all["successes"], 1);
        assert_eq!(all["success_bps"], 3333);
        let actual = read(&db, "days=1&account=alpha&channel=end&model=m")
            .await
            .unwrap();
        for (k, n) in [
            ("requests", 1),
            ("successes", 1),
            ("settled", 0),
            ("success_bps", 10000),
        ] {
            assert_eq!(actual[k], n);
        }
        assert_eq!(actual["traffic"][0]["attempts"], 1);
        assert_eq!(actual["revenue"], serde_json::json!([]));
        let beta = read(&db, "days=1&account=beta&model=m&channel=end")
            .await
            .unwrap();
        assert_eq!(beta["success_bps"], 0);
        assert_eq!(beta["settled"], 1);
        assert_eq!(
            beta["totals"],
            serde_json::json!({"charged":"53","uncached":"1","cached":"2","output":"3","missing":0})
        );
        let previous = read(&db, "days=7&channel=first").await.unwrap();
        assert_eq!(previous["requests"], 0);
        assert!(previous["success_bps"].is_null());
        assert_eq!(previous["traffic"][0]["attempts"], 1);
        sqlx::query("DELETE FROM router_channel_metric_samples WHERE attempt_trace=2")
            .execute(&db)
            .await
            .unwrap();
        let lost = read(&db, "").await.unwrap();
        assert_eq!(lost["unobserved"], 1);
        assert!(lost["success_bps"].is_null());
        sqlx::query("UPDATE relay_attempts SET registered_ms=0 WHERE ordinal=1")
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(read(&db, "").await.unwrap()["requests"], 2);
    }
}
