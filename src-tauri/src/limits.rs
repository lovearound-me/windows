//! The server's limits as the person sees them: a 429 says in `retry_after`
//! (seconds, in the body, and in the Retry-After header) when to try again.
//! Pure, so the tests run anywhere.
use serde_json::Value;

/// How long a refusal asks to wait, in the words the person reads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wait {
    /// Up to 90 seconds: «через минуту».
    Minute,
    /// Up to 20 minutes: «через несколько минут».
    Minutes,
    /// Longer, or not said: «через час».
    Hour,
}

pub fn wait(retry_after: Option<u64>) -> Wait {
    match retry_after {
        Some(secs) if secs <= 90 => Wait::Minute,
        Some(secs) if secs <= 20 * 60 => Wait::Minutes,
        _ => Wait::Hour,
    }
}

/// `retry_after` from a 429's body, else its Retry-After header, else unknown.
pub fn retry_after(body: &Value, header: Option<&str>) -> Option<u64> {
    let said = &body["retry_after"];
    said.as_u64()
        .or_else(|| said.as_f64().filter(|s| s.is_finite() && *s >= 0.0).map(|s| s.ceil() as u64))
        .or_else(|| header.and_then(|h| h.trim().parse().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_wait_by_seconds() {
        assert_eq!(wait(Some(0)), Wait::Minute);
        assert_eq!(wait(Some(1)), Wait::Minute);
        assert_eq!(wait(Some(90)), Wait::Minute);
        assert_eq!(wait(Some(91)), Wait::Minutes);
        assert_eq!(wait(Some(1200)), Wait::Minutes);
        assert_eq!(wait(Some(1201)), Wait::Hour);
        assert_eq!(wait(Some(3600)), Wait::Hour);
        assert_eq!(wait(None), Wait::Hour);
    }

    #[test]
    fn retry_after_from_the_body_first() {
        assert_eq!(retry_after(&json!({ "code": "too_many", "retry_after": 42 }), Some("7")), Some(42));
        assert_eq!(retry_after(&json!({ "retry_after": 1.2 }), None), Some(2));
        assert_eq!(retry_after(&json!({ "code": "too_many" }), Some(" 300 ")), Some(300));
        assert_eq!(retry_after(&Value::Null, Some("300")), Some(300));
        assert_eq!(retry_after(&json!({ "retry_after": "soon" }), Some("Wed, 21 Oct 2026 07:28:00 GMT")), None);
        assert_eq!(retry_after(&json!({ "retry_after": -5 }), None), None);
        assert_eq!(retry_after(&json!({}), None), None);
    }
}
