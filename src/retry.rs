use crate::{RainyError, Result};
use std::time::Duration;
use tokio::time::sleep;

/// Configuration for retry logic with exponential backoff.
///
/// `RetryConfig` defines the parameters for retrying failed operations,
/// such as the maximum number of retries and the delay between attempts.
#[derive(Debug, Clone)]
pub struct RetryConfig {
    /// The maximum number of retry attempts to make.
    pub max_retries: u32,

    /// The base delay between retries, in milliseconds. This is the starting point
    /// for the exponential backoff calculation.
    pub base_delay_ms: u64,

    /// The maximum possible delay between retries, in milliseconds.
    pub max_delay_ms: u64,

    /// The multiplier for the exponential backoff. Each subsequent delay is
    /// multiplied by this factor.
    pub backoff_multiplier: f64,

    /// A flag indicating whether to add a random jitter to the delay time.
    /// Jitter helps to prevent a "thundering herd" problem in distributed systems.
    pub jitter: bool,
}

impl Default for RetryConfig {
    /// Creates a default `RetryConfig`.
    ///
    /// The default settings are:
    /// - `max_retries`: 3
    /// - `base_delay_ms`: 1000 (1 second)
    /// - `max_delay_ms`: 30000 (30 seconds)
    /// - `backoff_multiplier`: 2.0
    /// - `jitter`: true
    fn default() -> Self {
        Self {
            max_retries: 3,
            base_delay_ms: 1000,
            max_delay_ms: 30000,
            backoff_multiplier: 2.0,
            jitter: true,
        }
    }
}

impl RetryConfig {
    /// Creates a new `RetryConfig` with a specified maximum number of retries
    /// and default values for other settings.
    ///
    /// # Arguments
    ///
    /// * `max_retries` - The maximum number of times to retry an operation.
    pub fn new(max_retries: u32) -> Self {
        Self {
            max_retries,
            ..Default::default()
        }
    }

    /// Calculates the delay duration for a specific retry attempt.
    ///
    /// The delay is calculated using exponential backoff, and optionally includes jitter.
    ///
    /// # Arguments
    ///
    /// * `attempt` - The current retry attempt number (starting from 0).
    ///
    /// # Returns
    ///
    /// A `Duration` to wait before the next attempt.
    pub fn delay_for_attempt(&self, attempt: u32) -> Duration {
        let max_delay = self.max_delay_ms as f64;
        let base_delay = self.base_delay_ms as f64;
        let multiplier = self
            .backoff_multiplier
            .powi(attempt.min(i32::MAX as u32) as i32);
        let mut delay = base_delay * multiplier;

        // A misconfigured multiplier (negative, NaN, or overflowing) must never
        // produce a zero-delay hot loop or an unbounded sleep.
        if !delay.is_finite() || delay < 0.0 {
            delay = max_delay;
        }

        // Add jitter if enabled (±25%)
        if self.jitter && attempt > 0 {
            delay *= 0.75 + 0.5 * unit_jitter();
        }

        // Cap at maximum delay
        delay = delay.min(max_delay);

        Duration::from_millis(delay as u64)
    }
}

/// Returns a non-cryptographic value in `[0.0, 1.0)` for backoff jitter.
///
/// Jitter only needs to de-correlate concurrent clients, so the standard
/// library's randomly keyed SipHash is sufficient and avoids a dedicated RNG
/// dependency in the default build.
fn unit_jitter() -> f64 {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    if let Ok(elapsed) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        hasher.write_u128(elapsed.as_nanos());
    }
    // Use the top 53 bits so the result is exactly representable as f64.
    (hasher.finish() >> 11) as f64 / (1u64 << 53) as f64
}

/// Executes an asynchronous operation with retry logic based on the provided `RetryConfig`.
///
/// This function will repeatedly call the `operation` closure until it succeeds,
/// or until the maximum number of retries is reached.
///
/// # Type Parameters
///
/// * `F` - The type of the operation, which must be a closure that returns a future.
/// * `Fut` - The type of the future returned by the closure.
/// * `T` - The success type of the `Result` returned by the future.
///
/// # Arguments
///
/// * `config` - The `RetryConfig` to use for the retry logic.
/// * `operation` - The asynchronous operation to execute.
///
/// # Returns
///
/// A `Result` containing the success value `T` if the operation succeeds,
/// or the last `RainyError` if all retry attempts fail.
pub async fn retry_with_backoff<F, Fut, T>(config: &RetryConfig, operation: F) -> Result<T>
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    let mut last_error = None;

    for attempt in 0..=config.max_retries {
        match operation().await {
            Ok(result) => return Ok(result),
            Err(error) => {
                // Check if error is retryable
                if !error.is_retryable() || attempt == config.max_retries {
                    return Err(error);
                }

                // A server hint wins, but remains bounded by the local retry
                // budget. This helper is used only for explicitly safe
                // operations by the main client.
                let delay = error
                    .retry_after()
                    .map(|seconds| {
                        Duration::from_secs(seconds).min(Duration::from_millis(config.max_delay_ms))
                    })
                    .unwrap_or_else(|| config.delay_for_attempt(attempt));

                #[cfg(feature = "tracing")]
                tracing::warn!(
                    "Request failed (attempt {}/{}), retrying in {:?}: {}",
                    attempt + 1,
                    config.max_retries + 1,
                    delay,
                    error
                );

                last_error = Some(error);

                // Wait before retrying
                if attempt < config.max_retries {
                    sleep(delay).await;
                }
            }
        }
    }

    // This should never be reached, but just in case
    Err(last_error.unwrap_or_else(|| RainyError::Network {
        message: "All retry attempts failed".to_string(),
        retryable: false,
        source_error: None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_delay_calculation() {
        let config = RetryConfig::default();

        // Test the exponential bounds; jitter is intentionally random.
        let delay0 = config.delay_for_attempt(0);
        let delay1 = config.delay_for_attempt(1);
        let delay2 = config.delay_for_attempt(2);

        assert!(delay0.as_millis() >= 1000);
        assert!(delay1.as_millis() >= 750);
        assert!(delay1.as_millis() <= 2500);
        assert!(delay2.as_millis() >= 3000);
        assert!(delay2.as_millis() <= 6000);
        assert!(delay2.as_millis() <= 30000);
    }

    #[test]
    fn jitter_stays_within_its_unit_interval() {
        for _ in 0..1_000 {
            let value = unit_jitter();
            assert!((0.0..1.0).contains(&value));
        }
    }

    #[test]
    fn invalid_multipliers_fall_back_to_the_maximum_delay() {
        for multiplier in [f64::NAN, f64::INFINITY, -2.0] {
            let config = RetryConfig {
                backoff_multiplier: multiplier,
                jitter: false,
                ..RetryConfig::default()
            };
            assert_eq!(config.delay_for_attempt(3), Duration::from_millis(30_000));
        }
    }

    #[test]
    fn large_attempt_numbers_are_capped() {
        let config = RetryConfig::default();
        assert!(config.delay_for_attempt(u32::MAX) <= Duration::from_millis(30_000));
    }
}
