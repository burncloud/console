//! Mutating operations with allowlisted routes and checked receipts.
use super::{field, Fault, Ops, Transport};
use serde::Serialize;
use serde_json::{json, Value};

/// Key enforcement action.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeyChange {
    /// Disable a key.
    Disable,
    /// Permanently revoke a key.
    Revoke,
}

/// Spend limit period.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Period {
    /// Calendar day.
    Daily,
    /// Calendar month.
    Monthly,
    /// Entire key lifetime.
    Lifetime,
}

fn key(account: &str, key_id: &str) -> Result<(), Fault> {
    if !field(account)
        || key_id.len() != 32
        || !key_id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(Fault::Invalid);
    }
    Ok(())
}

impl<T: Transport> Ops<T> {
    fn echo(&mut self, path: &str, body: &Value) -> Result<(), Fault> {
        let response: Value = self.exchange(path, Some(body.clone()))?;
        (body == &response).then_some(()).ok_or(Fault::Protocol)
    }

    /// Enable or suspend a customer account.
    ///
    /// # Errors
    /// Rejects an invalid account or a mismatching acknowledgement.
    pub fn set_enabled(&mut self, account: &str, enabled: bool) -> Result<(), Fault> {
        if !field(account) {
            return Err(Fault::Invalid);
        }
        self.echo(
            "accounts/status",
            &json!({"account":account,"enabled":enabled}),
        )
    }

    /// Bind a key change to both account and public key identifier.
    ///
    /// # Errors
    /// Rejects malformed identifiers and incorrect receipts.
    pub fn change_key(
        &mut self,
        account: &str,
        key_id: &str,
        change: KeyChange,
    ) -> Result<(), Fault> {
        key(account, key_id)?;
        let path = if change == KeyChange::Disable {
            "keys/disable"
        } else {
            "keys/revoke"
        };
        let reply: Value = self.exchange(path, Some(json!({"account":account,"key_id":key_id})))?;
        (reply == json!({"key_id":key_id}))
            .then_some(())
            .ok_or(Fault::Protocol)
    }

    /// Replace the entire key policy. None removes a limit. A zero limit is retained.
    ///
    /// # Errors
    /// Rejects malformed identifiers, oversized USD nanos or mismatching receipts.
    pub fn limits(
        &mut self,
        account: &str,
        key_id: &str,
        rpm: Option<u32>,
        spend: Option<(Period, u64)>,
    ) -> Result<(), Fault> {
        key(account, key_id)?;
        if spend.is_some_and(|(_, n)| i64::try_from(n).is_err()) {
            return Err(Fault::Invalid);
        }
        let period = spend.map(|(p, _)| p);
        let usd = spend.map(|(_, n)| format!("{}.{:09}", n / 1_000_000_000, n % 1_000_000_000));
        self.echo(
            "keys/limits",
            &json!({"account":account,"key_id":key_id,"rpm":rpm,"period":period,"amount":usd}),
        )
    }

    /// Publish or withdraw an existing mapping based on the exact catalog revision.
    ///
    /// # Errors
    /// Conflicting updates or unverifiable responses require a fresh catalog read.
    pub fn set_listed(
        &mut self,
        model: &str,
        channel: &str,
        updated_at: i64,
        listed: bool,
    ) -> Result<i64, Fault> {
        if !field(model) || !field(channel) || !(0..i64::MAX).contains(&updated_at) {
            return Err(Fault::Invalid);
        }
        let status = if listed { "listed" } else { "delisted" };
        let data = json!({"model":model,"channel":channel,"updated_at":updated_at,"status":status});
        let result: Value = self.exchange("catalog", Some(data))?;
        let revision = result["updated_at"].as_i64().ok_or(Fault::Protocol)?;
        if result["model"] != model
            || result["channel"] != channel
            || result["status"] != status
            || revision <= updated_at
            || result["max_output_tokens"].as_i64().is_none_or(|n| n <= 0)
        {
            return Err(Fault::Protocol);
        }
        Ok(revision)
    }

    /// Explicit decision on one published price candidate identifier.
    ///
    /// # Errors
    /// Requires an authorized operator. A server conflict must not be retried blindly.
    pub fn review_price(&mut self, id: &str, confirm: bool) -> Result<(), Fault> {
        if !field(id) {
            return Err(Fault::Invalid);
        }
        let (route, state) = if confirm {
            ("confirm", "confirmed")
        } else {
            ("reject", "rejected")
        };
        let r: Value = self.exchange(&format!("price-reviews/{route}"), Some(json!({"id":id})))?;
        (r == json!({"id":id,"state":state}))
            .then_some(())
            .ok_or(Fault::Protocol)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Mirror;
    impl Transport for Mirror {
        fn send(
            &mut self,
            method: &str,
            path: &str,
            csrf: &str,
            body: Option<&str>,
        ) -> Result<(u16, String), Fault> {
            assert_eq!(method, "POST");
            assert_eq!(csrf, "proof");
            let mut data: Value = serde_json::from_str(body.unwrap()).unwrap();
            match path {
                "/ops/v1/accounts/status" => assert_eq!(data["enabled"], false),
                "/ops/v1/keys/limits" => {
                    if data["rpm"].is_null() {
                        assert!(data["amount"].is_null() && data["period"].is_null());
                    } else {
                        assert_eq!(data["amount"], "0.000000000");
                        assert_eq!(data["period"], "daily");
                        assert_eq!(data["rpm"], 0);
                    }
                }
                "/ops/v1/keys/disable" | "/ops/v1/keys/revoke" => {
                    data = json!({"key_id":data["key_id"]});
                }
                "/ops/v1/catalog" => {
                    data["updated_at"] = json!(101);
                    data["max_output_tokens"] = json!(1000);
                }
                "/ops/v1/price-reviews/reject" => data["state"] = json!("rejected"),
                "/ops/v1/price-reviews/confirm" => data["state"] = json!("confirmed"),
                _ => panic!(),
            }
            Ok((200, data.to_string()))
        }
    }
    #[test]
    fn typed_updates_use_the_exact_target_and_preserve_zero_limits() {
        let mut op = Ops {
            io: Mirror,
            actor: "ops_admin".into(),
            csrf: "proof".into(),
            directory: Vec::new(),
            reviewed_page: Vec::new(),
        };
        let id = "a".repeat(32);
        op.set_enabled("c", false).unwrap();
        op.change_key("c", &id, KeyChange::Disable).unwrap();
        op.change_key("c", &id, KeyChange::Revoke).unwrap();
        op.limits("c", &id, None, None).unwrap();
        op.limits("c", &id, Some(0), Some((Period::Daily, 0)))
            .unwrap();
        assert_eq!(
            op.limits("c", &id, None, Some((Period::Lifetime, u64::MAX))),
            Err(Fault::Invalid)
        );
        assert_eq!(op.set_listed("m", "a", 100, false), Ok(101));
        assert_eq!(op.set_listed("m", "a", 101, true), Err(Fault::Protocol));
        op.review_price("p", true).unwrap();
        op.review_price("p", false).unwrap();
    }
}
