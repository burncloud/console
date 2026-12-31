//! Operator grants belong to the database. Startup configuration provisions identities only.
use crate::{session, Actor, ApiError, ApiResult, State};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Operator {
    username: String,
    pub(crate) password: String,
    profile: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    account: String,
    profile: String,
    revision: i64,
}

fn invalid() -> ApiError {
    ApiError::new(422, "invalid_input")
}

fn configurable(profile: &str) -> bool {
    matches!(
        profile,
        "auditor" | "support" | "catalog" | "finance" | "disabled"
    )
}

fn operator_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("ops.") else {
        return false;
    };
    (1..=32).contains(&rest.len())
        && rest.as_bytes()[0].is_ascii_alphanumeric()
        && rest
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}

fn registered(operators: &[Operator]) -> Result<Vec<&str>, ApiError> {
    let mut names = HashSet::new();
    let mut credentials = HashSet::new();
    if operators.len() > 32
        || operators.iter().any(|op| {
            !operator_name(&op.username)
                || !session::valid_password(&op.password)
                || !configurable(&op.profile)
                || !names.insert(op.username.as_str())
                || !credentials.insert(op.password.as_str())
        })
    {
        return Err(invalid());
    }
    Ok(names.into_iter().collect())
}

pub(crate) async fn bootstrap(state: &State, operators: &[Operator]) -> Result<(), ApiError> {
    let names = registered(operators)?;
    let mut credentials = Vec::new();
    for op in operators {
        let salt = session::random()?;
        credentials.push((salt, session::derive(op.password.clone(), salt).await?));
    }
    let mut tx = state.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(21163457, 2)")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE console_accounts SET provisioned=false, enabled=false, operator_profile='disabled',
                profile_revision=profile_revision+1, salt=$2, password_digest=$3
          WHERE role='admin' AND account<>'ops_admin' AND provisioned AND NOT (username=ANY($1))",
    )
    .bind(names)
    .bind(session::random::<32>()?.as_slice())
    .bind(session::random::<32>()?.as_slice())
    .execute(&mut *tx)
    .await?;
    for (op, (salt, digest)) in operators.iter().zip(credentials) {
        let id = format!("ops_{:032x}", u128::from_be_bytes(session::random()?));
        let result = sqlx::query(
            "INSERT INTO console_accounts AS a
                (account,username,role,salt,password_digest,operator_profile,enabled,provisioned)
             VALUES ($1,$2,'admin',$3,$4,$5,$5<>'disabled',true)
             ON CONFLICT (username) DO UPDATE SET
                salt=EXCLUDED.salt,password_digest=EXCLUDED.password_digest,provisioned=true,
                operator_profile=CASE WHEN EXCLUDED.enabled THEN a.operator_profile ELSE 'disabled' END,
                enabled=EXCLUDED.enabled AND a.enabled,
                profile_revision=a.profile_revision+CASE WHEN a.enabled AND NOT EXCLUDED.enabled THEN 1 ELSE 0 END
             WHERE a.role='admin' AND a.account<>'ops_admin'")
            .bind(&id)
            .bind(&op.username)
            .bind(salt.as_slice())
            .bind(digest.as_slice())
            .bind(&op.profile)
            .execute(&mut *tx)
            .await?;
        if result.rows_affected() != 1 {
            return Err(ApiError::new(409, "username_taken"));
        }
    }
    tx.commit().await?;
    Ok(())
}

fn permitted(profile: &str, method: &str, path: &str) -> bool {
    let owner = profile == "owner";
    let audit = profile == "auditor";
    let finance = profile == "finance";
    let support = profile == "support";
    let catalog = profile == "catalog";
    match (method, path) {
        ("GET", "/operators")
        | (
            "POST",
            "/token-gate" | "/operators/profile" | "/credits" | "/holds/settle" | "/holds/release",
        ) => owner,
        ("GET", "/approvals")
        | (
            "POST",
            "/approvals/request" | "/approvals/confirm" | "/approvals/reject"
            | "/approvals/recover",
        ) => owner || finance,
        ("POST", "/reports/audit" | "/reports/failures")
        | ("GET", "/audit" | "/health" | "/health/history" | "/request-trace") => owner || audit,
        ("GET", "/accounts") => owner || audit || support || finance,
        ("GET", "/token-gate" | "/alerts" | "/keys") => owner || audit || support,
        ("GET", "/approval-balances" | "/ledger" | "/holds" | "/holds/waiting" | "/stats") => {
            owner || audit || finance
        }
        ("POST", "/reports/official") | ("GET", "/prices" | "/catalog" | "/price-reviews") => {
            owner || audit || catalog
        }
        (
            "POST",
            "/alerts/ack" | "/accounts/status" | "/keys/limits" | "/keys/disable" | "/keys/revoke",
        ) => owner || support,
        ("POST", "/catalog" | "/price-reviews/confirm" | "/price-reviews/reject") => {
            owner || catalog
        }
        _ => false,
    }
}

pub(crate) async fn authorize(
    state: &State,
    actor: &Actor,
    method: &str,
    path: &str,
) -> Result<(), ApiError> {
    if permitted(&profile(state, actor).await?, method, path) {
        Ok(())
    } else {
        Err(ApiError::new(403, "forbidden"))
    }
}

pub(crate) async fn profile(state: &State, actor: &Actor) -> Result<String, ApiError> {
    let denied = ApiError::new(403, "forbidden");
    if !state.ops || actor.role != "admin" {
        return Err(denied);
    }
    let profile: Option<String> = sqlx::query_scalar(
        "SELECT operator_profile FROM console_accounts WHERE account=$1 AND username=$2
             AND role='admin' AND enabled AND provisioned",
    )
    .bind(&actor.account)
    .bind(&actor.username)
    .fetch_optional(&state.db)
    .await?;
    profile.ok_or(denied)
}

type Row = (String, String, String, bool, i64);

fn render((account, username, profile, enabled, revision): Row) -> Value {
    json!({"account":account,"username":username,"profile":profile,"enabled":enabled,"revision":revision})
}

pub(crate) async fn list(state: &State, query: &str) -> ApiResult {
    if !query.is_empty() {
        return Err(invalid());
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT account,username,operator_profile,enabled,profile_revision FROM console_accounts
         WHERE role='admin' AND provisioned ORDER BY username",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(json!({"operators":rows.into_iter().map(render).collect::<Vec<_>>()}))
}

pub(crate) async fn set(state: &State, body: &[u8]) -> ApiResult {
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(invalid());
    }
    let change: Change = serde_json::from_slice(body).map_err(|_| invalid())?;
    if !configurable(&change.profile)
        || change.revision < 1
        || !change.account.strip_prefix("ops_").is_some_and(|id| {
            id.len() == 32
                && id
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
    {
        return Err(invalid());
    }
    let mut tx = state.db.begin().await?;
    let (profile, revision): (String, i64) = sqlx::query_as(
        "SELECT operator_profile,profile_revision FROM console_accounts
         WHERE role='admin' AND account=$1 AND provisioned AND account<>'ops_admin' FOR UPDATE",
    )
    .bind(&change.account)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::new(404, "unknown_operator"))?;
    if revision != change.revision || profile == change.profile || revision == i64::MAX {
        return Err(ApiError::new(409, "stale_profile"));
    }
    let row: Row=sqlx::query_as(
        "UPDATE console_accounts SET operator_profile=$2,enabled=($2<>'disabled'),profile_revision=profile_revision+1
         WHERE account=$1 RETURNING account,username,operator_profile,enabled,profile_revision")
        .bind(&change.account).bind(&change.profile).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(render(row))
}

#[cfg(test)]
mod tests {
    use super::{operator_name, permitted, registered, Operator};

    #[test]
    fn provisioning_only_allows_unique_named_non_owner_operators() {
        for name in ["ops.1", "ops.a-b_0.x", &format!("ops.{}", "y".repeat(32))] {
            assert!(operator_name(name));
        }
        for name in [
            "ops.",
            "Ops.a",
            "ops.-user",
            "ops.A",
            "ops.a@b",
            "admin",
            "xops.test",
            "ops.a ",
            "ops.客",
            &format!("ops.{}", "y".repeat(33)),
        ] {
            assert!(!operator_name(name));
        }
        let mut operators: Vec<Operator> = (0..32)
            .map(|n| Operator {
                username: format!("ops.user{n}"),
                password: format!("fixture-{n:02}"),
                profile: "auditor".into(),
            })
            .collect();
        assert_eq!(registered(&operators).unwrap().len(), 32);
        operators.push(Operator {
            username: "ops.extra".into(),
            password: "fixture-extra".into(),
            profile: "support".into(),
        });
        assert!(registered(&operators).is_err());
        operators.pop();
        operators[0].password = operators[1].password.clone();
        assert!(registered(&operators).is_err());
        operators[0].password = "invalid".into();
        assert!(registered(&operators).is_err());
        operators[0].password = "fixture-valid".into();
        operators[0].username = operators[1].username.clone();
        assert!(registered(&operators).is_err());
        operators[0].username = "ops.valid".into();
        operators[0].profile = "owner".into();
        assert!(registered(&operators).is_err());
    }

    #[test]
    fn route_permissions_are_method_specific_and_deny_unknown_routes() {
        for role in [
            "owner", "auditor", "support", "finance", "catalog", "customer",
        ] {
            assert_eq!(
                permitted(role, "GET", "/request-trace"),
                matches!(role, "owner" | "auditor")
            );
            assert!(!permitted(role, "POST", "/request-trace"));
        }
        for (profile, read, write) in [
            ("owner", "/operators", "/operators/profile"),
            ("auditor", "/audit", ""),
            ("support", "/accounts", "/keys/disable"),
            ("catalog", "/catalog", "/price-reviews/confirm"),
            ("finance", "/ledger", "/approvals/confirm"),
        ] {
            assert!(permitted(profile, "GET", read));
            assert!(!permitted(profile, "PUT", read));
            assert!(!permitted(profile, "GET", "/new-api"));
            assert!(!permitted(profile, "POST", "/new-api"));
            if !write.is_empty() {
                assert!(permitted(profile, "POST", write));
                assert!(!permitted(profile, "GET", write));
            }
            assert_eq!(
                permitted(profile, "POST", "/catalog"),
                matches!(profile, "owner" | "catalog")
            );
            assert_eq!(
                permitted(profile, "POST", "/accounts/status"),
                matches!(profile, "owner" | "support")
            );
            assert_eq!(
                permitted(profile, "GET", "/approvals"),
                matches!(profile, "owner" | "finance")
            );
            assert_eq!(
                permitted(profile, "POST", "/approvals/request"),
                matches!(profile, "owner" | "finance")
            );
            for path in [
                "/operators/profile",
                "/credits",
                "/holds/settle",
                "/holds/release",
            ] {
                assert_eq!(permitted(profile, "POST", path), profile == "owner");
            }
        }
        for role in ["customer", "disabled", "unknown"] {
            assert!(!permitted(role, "GET", "/accounts"));
            assert!(!permitted(role, "POST", "/operators/profile"));
        }
    }
}
