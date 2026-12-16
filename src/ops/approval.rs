use crate::{ApiError, Funding};
use serde_json::Value;

pub(super) fn check_test_payment(funding: Funding, input: &Value) -> Result<(), ApiError> {
    if funding == Funding::TestReceipts {
        return Ok(());
    }
    if let Some(reference) = input["credit_id"].as_str() {
        let normalized = reference.to_ascii_lowercase();
        if normalized
            .strip_prefix("awx-mock-")
            .or_else(|| normalized.strip_prefix("awx-demo-"))
            .is_some_and(|suffix| {
                suffix.len() == 64 && suffix.bytes().all(|b| b.is_ascii_hexdigit())
            })
        {
            return Err(ApiError::new(403, "test_payment_disabled"));
        }
    }
    Ok(())
}
