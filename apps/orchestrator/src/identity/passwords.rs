use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
};
use rand_core::{OsRng, RngCore};

use super::IdentityError;

// Shared by hashing and verification. The permit stays with uncancellable CPU work.
static HASH_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

/// Verified when no account matches; Argon2's default parameters, as `hash` uses.
pub(super) const DUMMY: &str = "$argon2id$v=19$m=19456,t=2,p=1$d/c+Rv9LNz04V+YxO1vG1w$bB3cTCdN5nGRoNKI72l8I0U5u+M5QFmqNOke/Wy8hcw";

pub fn validate_login(login: &str) -> Result<(), IdentityError> {
    let valid_login = login
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte));
    let valid_first = login
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    if !(3..=64).contains(&login.len()) || !valid_login || !valid_first {
        return Err(IdentityError::InvalidInput);
    }
    Ok(())
}

pub fn validate(login: &str, password: &str) -> Result<(), IdentityError> {
    validate_login(login)?;
    if !(12..=1024).contains(&password.len()) {
        return Err(IdentityError::InvalidInput);
    }
    Ok(())
}

async fn slot() -> Result<tokio::sync::SemaphorePermit<'static>, IdentityError> {
    tokio::time::timeout(std::time::Duration::from_secs(2), HASH_SLOTS.acquire())
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or(IdentityError::Busy)
}

pub async fn hash(password: &str) -> Result<String, IdentityError> {
    let permit = slot().await?;
    let password = password.to_owned();
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        Argon2::default()
            .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
            .map(|hash| hash.to_string())
            .map_err(hash_error)
    })
    .await
    .map_err(|error| IdentityError::Password(error.into()))?
}

// password-hash implements std::error::Error only with its `std` feature; its messages hold no input.
fn hash_error(error: argon2::password_hash::Error) -> IdentityError {
    IdentityError::Password(error.to_string().into())
}

pub async fn verify(password: &str, verifier: String) -> Result<(), IdentityError> {
    let permit = slot().await?;
    let password = password.to_owned();
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let parsed = PasswordHash::new(&verifier).map_err(hash_error)?;
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .map_err(|_| IdentityError::Unauthorized)
    })
    .await
    .map_err(|error| IdentityError::Password(error.into()))?
}

pub fn token() -> String {
    let mut bytes = [0_u8; 32];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_dummy_verifier_parses_and_rejects() {
        assert!(matches!(
            verify("any password at all", DUMMY.into()).await,
            Err(IdentityError::Unauthorized)
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn saturated_hash_capacity_waits_briefly_for_a_slot_then_refuses() {
        let verifier = hash("a long real password").await.unwrap();
        let capacity = HASH_SLOTS.acquire_many(4).await.unwrap();
        assert!(matches!(
            hash("another real password").await,
            Err(IdentityError::Busy)
        ));
        let waiting = tokio::spawn(verify("a long real password", verifier));
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        drop(capacity);
        waiting.await.unwrap().unwrap();
    }
}
