use crate::ApiError;
use ring::{
    pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use std::num::NonZeroU32;
use tokio::sync::Semaphore;
static HASH_WORKERS: Semaphore = Semaphore::const_new(4);

fn unavailable() -> ApiError {
    ApiError::new(503, "authentication_unavailable")
}

fn limited() -> ApiError {
    ApiError::new(429, "rate_limited")
}

pub(crate) fn valid_password(password: &str) -> bool {
    (10..=256).contains(&password.len()) && !password.contains('\0')
}

pub(crate) fn random<const N: usize>() -> Result<[u8; N], ApiError> {
    let mut bytes = [0_u8; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| unavailable())?;
    Ok(bytes)
}

pub(crate) async fn derive(password: String, salt: [u8; 32]) -> Result<[u8; 32], ApiError> {
    let permit = HASH_WORKERS.try_acquire().map_err(|_| limited())?;
    let rounds = NonZeroU32::new(600_000).ok_or_else(unavailable)?;
    tokio::task::spawn_blocking(move || {
        let mut key = [0_u8; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            rounds,
            &salt,
            password.as_bytes(),
            &mut key,
        );
        drop(permit);
        key
    })
    .await
    .map_err(|_| unavailable())
}
