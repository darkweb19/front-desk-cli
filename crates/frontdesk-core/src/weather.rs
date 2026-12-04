//! Bounded lookup of the current Toronto observation from Environment and
//! Climate Change Canada's GeoMet feed.

use std::io::{self, Read};
use std::process::{Command, Stdio};

use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use thiserror::Error;

const TORONTO_ENDPOINT: &str =
    "https://api.weather.gc.ca/collections/citypageweather-realtime/items/on-143?f=json";
const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);
const MAX_RESPONSE_SIZE: usize = 1 << 20;
const MAX_AGE: Duration = Duration::hours(3);
const MAX_CLOCK_SKEW: Duration = Duration::minutes(5);

#[derive(Debug, Error)]
pub(crate) enum WeatherError {
    #[error("could not start the Toronto weather request: {0}")]
    Request(#[from] io::Error),
    #[error("could not transfer Toronto weather")]
    TransferFailed,
    #[error("Toronto weather feed returned HTTP {0}")]
    HttpStatus(u16),
    #[error("could not read Toronto weather: {0}")]
    Read(io::Error),
    #[error("Toronto weather response exceeds {MAX_RESPONSE_SIZE} bytes")]
    ResponseTooLarge,
    #[error("could not decode Toronto weather: {0}")]
    Decode(#[from] serde_json::Error),
    #[error("Toronto weather feed has no complete current observation")]
    Incomplete,
    #[error("Toronto weather condition contains invalid text")]
    InvalidCondition,
    #[error("Toronto weather observation is outside the current time window")]
    Stale,
}

/// Return the latest complete Toronto observation in the legacy report format.
/// Callers should fall back to `Weather unavailable` when this fails.
pub(crate) fn toronto() -> Result<String, WeatherError> {
    let body = request(TORONTO_ENDPOINT)?;
    let feature: Feature = serde_json::from_slice(&body)?;
    format_current_toronto(&feature, Utc::now())
}

fn request(endpoint: &str) -> Result<Vec<u8>, WeatherError> {
    #[cfg(windows)]
    let binary = {
        let system_root = std::env::var_os("SystemRoot")
            .ok_or_else(|| io::Error::other("Windows system folder is unavailable"))?;
        std::path::PathBuf::from(system_root)
            .join("System32")
            .join("curl.exe")
    };
    #[cfg(not(windows))]
    let binary = "/usr/bin/curl";

    let timeout = REQUEST_TIMEOUT.as_secs().to_string();
    let max_response_size = MAX_RESPONSE_SIZE.to_string();
    let mut command = Command::new(binary);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = command
        .args([
            "--disable",
            "--globoff",
            "--silent",
            "--show-error",
            "--fail",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--location",
            "--max-redirs",
            "5",
            "--connect-timeout",
            &timeout,
            "--max-time",
            &timeout,
            "--max-filesize",
            &max_response_size,
            "--user-agent",
            concat!("FrontDesk/", env!("CARGO_PKG_VERSION")),
            "--write-out",
            "\n%{http_code}",
            "--url",
            endpoint,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("weather response pipe is unavailable"))?;
    let mut bytes = Vec::new();
    stdout
        .take((MAX_RESPONSE_SIZE + 5) as u64)
        .read_to_end(&mut bytes)
        .map_err(WeatherError::Read)?;
    if bytes.len() > MAX_RESPONSE_SIZE + 4 {
        let _ = child.kill();
        let _ = child.wait();
        return Err(WeatherError::ResponseTooLarge);
    }

    if !child.wait()?.success() {
        return Err(WeatherError::TransferFailed);
    }
    let marker = bytes
        .iter()
        .rposition(|byte| *byte == b'\n')
        .ok_or_else(|| io::Error::other("weather response has no HTTP status"))?;
    let status = std::str::from_utf8(&bytes[marker + 1..])
        .ok()
        .and_then(|status| status.parse::<u16>().ok())
        .ok_or_else(|| io::Error::other("weather response has an invalid HTTP status"))?;
    if status != 200 {
        return Err(WeatherError::HttpStatus(status));
    }
    let body = bytes[..marker].to_vec();
    if body.len() > MAX_RESPONSE_SIZE {
        return Err(WeatherError::ResponseTooLarge);
    }
    Ok(body)
}

fn format_current_toronto(feature: &Feature, now: DateTime<Utc>) -> Result<String, WeatherError> {
    let properties = &feature.properties;
    let observation = properties
        .current_conditions
        .as_ref()
        .ok_or(WeatherError::Incomplete)?;
    let condition = observation.condition.en.trim();
    let temperature = observation
        .temperature
        .value
        .en
        .ok_or(WeatherError::Incomplete)?;
    if properties.identifier != "on-143"
        || condition.is_empty()
        || !temperature.is_finite()
        || observation.temperature.units.en != "C"
    {
        return Err(WeatherError::Incomplete);
    }
    if condition
        .chars()
        .any(|character| character.is_control() || matches!(character, '\u{FFFE}' | '\u{FFFF}'))
    {
        return Err(WeatherError::InvalidCondition);
    }

    let age = now - observation.timestamp.en;
    if age > MAX_AGE || age < -MAX_CLOCK_SKEW {
        return Err(WeatherError::Stale);
    }

    Ok(format!(
        "{} / {} °C",
        condition,
        format_temperature(temperature)
    ))
}

// Rust's shortest round-trip decimal matches Go's `%g` default for ordinary
// Celsius values without adding trailing zeroes.
fn format_temperature(value: f64) -> String {
    value.to_string()
}

#[derive(Deserialize)]
struct Feature {
    properties: Properties,
}

#[derive(Deserialize)]
struct Properties {
    identifier: String,
    #[serde(rename = "currentConditions")]
    current_conditions: Option<CurrentConditions>,
}

#[derive(Deserialize)]
struct CurrentConditions {
    condition: EnglishText,
    temperature: Temperature,
    timestamp: Timestamp,
}

#[derive(Deserialize)]
struct Temperature {
    units: EnglishText,
    value: EnglishNumber,
}

#[derive(Deserialize)]
struct EnglishText {
    en: String,
}

#[derive(Deserialize)]
struct EnglishNumber {
    en: Option<f64>,
}

#[derive(Deserialize)]
struct Timestamp {
    en: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn feature(condition: &str, temperature: serde_json::Value, timestamp: &str) -> Feature {
        serde_json::from_value(json!({
            "properties": {
                "identifier": "on-143",
                "currentConditions": {
                    "timestamp": {"en": timestamp},
                    "condition": {"en": condition},
                    "temperature": {"units": {"en": "C"}, "value": {"en": temperature}}
                }
            }
        }))
        .unwrap()
    }

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-01-01T15:30:00Z")
            .unwrap()
            .to_utc()
    }

    #[test]
    fn formats_toronto_observations_like_the_legacy_report() {
        assert_eq!(
            format_current_toronto(
                &feature("Light Snow", json!(-1.2), "2026-01-01T15:00:00Z"),
                now(),
            )
            .unwrap(),
            "Light Snow / -1.2 °C"
        );
        assert_eq!(
            format_current_toronto(&feature("Clear", json!(0), "2026-01-01T15:00:00Z"), now(),)
                .unwrap(),
            "Clear / 0 °C"
        );
    }

    #[test]
    fn rejects_incomplete_invalid_and_out_of_window_observations() {
        for (condition, temperature, timestamp) in [
            (" ", json!(-1.2), "2026-01-01T15:00:00Z"),
            ("Snow\u{0}Fall", json!(-1.2), "2026-01-01T15:00:00Z"),
            ("Snow", json!(null), "2026-01-01T15:00:00Z"),
            ("Snow", json!(1.0), "2026-01-01T12:29:00Z"),
            ("Snow", json!(1.0), "2026-01-01T15:36:00Z"),
        ] {
            assert!(
                format_current_toronto(&feature(condition, temperature, timestamp), now()).is_err()
            );
        }
    }

    #[test]
    fn temperature_precision_matches_legacy_general_format() {
        assert_eq!(format_temperature(12.340_012_3), "12.3400123");
        assert_eq!(format_temperature(0.0), "0");
        assert_eq!(format_temperature(-0.0), "-0");
    }
}
