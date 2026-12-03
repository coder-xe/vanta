//! Built-in validator predicates matching `class-validator`'s decorator functions.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use serde_json::Value;

// ============================================================================
// Common validators
// ============================================================================

pub fn is_defined(value: &Value) -> bool {
    !value.is_null()
}

pub fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        _ => false,
    }
}

pub fn is_not_empty(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

pub fn equals(value: &Value, comparison: &Value) -> bool {
    value == comparison
}

pub fn not_equals(value: &Value, comparison: &Value) -> bool {
    value != comparison
}

pub fn is_in(value: &Value, possible_values: &[Value]) -> bool {
    possible_values.iter().any(|item| item == value)
}

pub fn is_not_in(value: &Value, possible_values: &[Value]) -> bool {
    !is_in(value, possible_values)
}

pub fn is_latitude(value: &Value) -> bool {
    let Some(lat) = as_f64_or_parse(value) else {
        return false;
    };
    (-90.0..=90.0).contains(&lat)
}

pub fn is_longitude(value: &Value) -> bool {
    let Some(lon) = as_f64_or_parse(value) else {
        return false;
    };
    (-180.0..=180.0).contains(&lon)
}

pub fn is_lat_long(value: &str) -> bool {
    let Some((lat_s, lon_s)) = value.split_once(',') else {
        return false;
    };
    let Ok(lat) = lat_s.trim().parse::<f64>() else {
        return false;
    };
    let Ok(lon) = lon_s.trim().parse::<f64>() else {
        return false;
    };
    (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)
}

fn as_f64_or_parse(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

// ============================================================================
// TypeChecker validators
// ============================================================================

pub fn is_string(value: &Value) -> bool {
    value.is_string()
}

pub fn is_boolean(value: &Value) -> bool {
    value.is_boolean()
}

pub fn is_number(value: &Value) -> bool {
    value
        .as_f64()
        .is_some_and(|n| !n.is_nan() && !n.is_infinite())
}

pub fn is_int(value: &Value) -> bool {
    match value {
        Value::Number(n) => {
            n.is_i64()
                || n.is_u64()
                || n.as_f64()
                    .is_some_and(|f| f.is_finite() && f.fract() == 0.0)
        }
        _ => false,
    }
}

pub fn is_array(value: &Value) -> bool {
    value.is_array()
}

pub fn is_object(value: &Value) -> bool {
    value.is_object()
}

pub fn is_enum(value: &Value, allowed: &[Value]) -> bool {
    is_in(value, allowed)
}

pub fn is_date_string(value: &str) -> bool {
    is_iso8601(value)
}

// ============================================================================
// Number validators
// ============================================================================

pub fn min(value: &Value, min_val: f64) -> bool {
    value.as_f64().is_some_and(|n| n >= min_val)
}

pub fn max(value: &Value, max_val: f64) -> bool {
    value.as_f64().is_some_and(|n| n <= max_val)
}

pub fn is_positive(value: &Value) -> bool {
    value.as_f64().is_some_and(|n| n > 0.0)
}

pub fn is_negative(value: &Value) -> bool {
    value.as_f64().is_some_and(|n| n < 0.0)
}

pub fn is_divisible_by(value: &Value, divisor: f64) -> bool {
    if divisor == 0.0 {
        return false;
    }
    value
        .as_f64()
        .is_some_and(|n| (n % divisor).abs() < 1e-9)
}

// ============================================================================
// String validators
// ============================================================================

pub fn length(value: &str, min_len: usize, max_len: Option<usize>) -> bool {
    let len = value.chars().count();
    len >= min_len && max_len.is_none_or(|m| len <= m)
}

pub fn min_length(value: &str, min_len: usize) -> bool {
    value.chars().count() >= min_len
}

pub fn max_length(value: &str, max_len: usize) -> bool {
    value.chars().count() <= max_len
}

pub fn is_byte_length(value: &str, min_bytes: usize, max_bytes: Option<usize>) -> bool {
    let len = value.len();
    len >= min_bytes && max_bytes.is_none_or(|m| len <= m)
}

pub fn contains(value: &str, seed: &str) -> bool {
    value.contains(seed)
}

pub fn not_contains(value: &str, seed: &str) -> bool {
    !value.contains(seed)
}

pub fn is_alpha(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|c| c.is_ascii_alphabetic())
}

pub fn is_alphanumeric(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|c| c.is_ascii_alphanumeric())
}

pub fn is_ascii(value: &str) -> bool {
    !value.is_empty() && value.is_ascii()
}

pub fn is_lowercase(value: &str) -> bool {
    value == value.to_lowercase()
}

pub fn is_uppercase(value: &str) -> bool {
    value == value.to_uppercase()
}

pub fn is_number_string(value: &str) -> bool {
    let s = value.trim();
    if s.is_empty() {
        return false;
    }
    let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

pub fn is_boolean_string(value: &str) -> bool {
    matches!(value, "true" | "false" | "1" | "0")
}

pub fn is_decimal(value: &str) -> bool {
    !value.is_empty() && value.trim().parse::<f64>().is_ok_and(|f| f.is_finite())
}

pub fn is_hexadecimal(value: &str) -> bool {
    let s = value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")).unwrap_or(value);
    !s.is_empty() && s.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn is_octal(value: &str) -> bool {
    let s = value.strip_prefix("0o").or_else(|| value.strip_prefix("0O")).unwrap_or(value);
    !s.is_empty() && s.chars().all(|c| matches!(c, '0'..='7'))
}

pub fn is_base64(value: &str) -> bool {
    if value.is_empty() || value.len() % 4 != 0 {
        return false;
    }
    let bytes = value.as_bytes();
    let pad = bytes.iter().rev().take_while(|&&b| b == b'=').count();
    if pad > 2 {
        return false;
    }
    bytes[..bytes.len() - pad]
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'+' || *b == b'/')
}

pub fn is_base32(value: &str) -> bool {
    if value.is_empty() || value.len() % 8 != 0 {
        return false;
    }
    let bytes = value.as_bytes();
    let pad = bytes.iter().rev().take_while(|&&b| b == b'=').count();
    if !matches!(pad, 0 | 1 | 3 | 4 | 6) {
        return false;
    }
    bytes[..bytes.len() - pad]
        .iter()
        .all(|b| matches!(b, b'A'..=b'Z' | b'2'..=b'7'))
}

pub fn is_base58(value: &str) -> bool {
    !value.is_empty()
        && value.chars().all(|c| {
            matches!(
                c,
                '1'..='9' | 'A'..='H' | 'J'..='N' | 'P'..='Z' | 'a'..='k' | 'm'..='z'
            )
        })
}

pub fn is_email(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    if local.is_empty()
        || local.len() > 64
        || domain.is_empty()
        || domain.len() > 255
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
    {
        return false;
    }
    if !local
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+/=?^_`{|}~.-".contains(c))
    {
        return false;
    }
    is_fqdn(domain)
}

pub fn is_fqdn(value: &str) -> bool {
    let host = value.strip_suffix('.').unwrap_or(value);
    if host.is_empty() || host.len() > 255 {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let Some(tld) = labels.last() else {
        return false;
    };
    if tld.len() < 2 || !tld.chars().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

pub fn is_url(value: &str) -> bool {
    if value.is_empty() || value.chars().any(char::is_whitespace) {
        return false;
    }
    let rest = if let Some(r) = value.strip_prefix("https://") {
        r
    } else if let Some(r) = value.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host_port.is_empty() {
        return false;
    }
    let host = if host_port.starts_with('[') {
        host_port
            .split(']')
            .next()
            .unwrap_or("")
            .trim_start_matches('[')
    } else if let Some((h, p)) = host_port.rsplit_once(':') {
        if !p.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        h
    } else {
        host_port
    };
    host == "localhost" || host.parse::<IpAddr>().is_ok() || is_fqdn(host)
}

pub fn is_uuid(value: &str, version: Option<u8>) -> bool {
    let parts: Vec<&str> = value.split('-').collect();
    if parts.len() != 5 {
        return false;
    }
    let expected_lens = [8, 4, 4, 4, 12];
    if !parts
        .iter()
        .zip(expected_lens)
        .all(|(p, l)| p.len() == l && p.chars().all(|c| c.is_ascii_hexdigit()))
    {
        return false;
    }
    if let Some(ver) = version {
        let ver_char = parts[2].chars().next().unwrap_or(' ');
        if ver_char.to_digit(16) != Some(u32::from(ver)) {
            return false;
        }
    }
    true
}

pub fn is_json(value: &str) -> bool {
    serde_json::from_str::<Value>(value).is_ok()
}

pub fn is_jwt(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    if parts.len() != 3 {
        return false;
    }
    parts.iter().all(|p| {
        !p.is_empty()
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    })
}

pub fn is_ip(value: &str, version: Option<u8>) -> bool {
    match version {
        Some(4) => value.parse::<Ipv4Addr>().is_ok(),
        Some(6) => value.parse::<Ipv6Addr>().is_ok(),
        None => value.parse::<IpAddr>().is_ok(),
        _ => false,
    }
}

pub fn is_port(value: &Value) -> bool {
    let port = match value {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.parse::<u64>().ok(),
        _ => None,
    };
    port.is_some_and(|p| p <= 65535)
}

pub fn is_mac_address(value: &str) -> bool {
    let sep = if value.contains(':') {
        ':'
    } else if value.contains('-') {
        '-'
    } else {
        return false;
    };
    let parts: Vec<&str> = value.split(sep).collect();
    parts.len() == 6
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()))
}

pub fn is_hex_color(value: &str) -> bool {
    let hex = value.strip_prefix('#').unwrap_or(value);
    matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn is_rgb_color(value: &str) -> bool {
    let inner = value
        .strip_prefix("rgb(")
        .or_else(|| value.strip_prefix("rgba("))
        .and_then(|s| s.strip_suffix(')'));
    let Some(inner) = inner else {
        return false;
    };
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    if !(parts.len() == 3 || (parts.len() == 4 && value.starts_with("rgba("))) {
        return false;
    }
    let rgb_ok = parts[..3]
        .iter()
        .all(|p| p.parse::<u8>().is_ok());
    if !rgb_ok {
        return false;
    }
    if parts.len() == 4 {
        parts[3].parse::<f64>().is_ok_and(|a| (0.0..=1.0).contains(&a))
    } else {
        true
    }
}

pub fn is_hsl(value: &str) -> bool {
    let inner = value
        .strip_prefix("hsl(")
        .or_else(|| value.strip_prefix("hsla("))
        .and_then(|s| s.strip_suffix(')'));
    let Some(inner) = inner else {
        return false;
    };
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    if !(parts.len() == 3 || (parts.len() == 4 && value.starts_with("hsla("))) {
        return false;
    }
    let h_ok = parts[0].parse::<f64>().is_ok_and(|h| (0.0..=360.0).contains(&h));
    let pct_ok = |s: &str| {
        s.strip_suffix('%')
            .and_then(|n| n.parse::<f64>().ok())
            .is_some_and(|v| (0.0..=100.0).contains(&v))
    };
    h_ok && pct_ok(parts[1]) && pct_ok(parts[2])
}

pub fn is_semver(value: &str) -> bool {
    let core_and_build = value.split('+').next().unwrap_or(value);
    let core = core_and_build.split('-').next().unwrap_or(core_and_build);
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3 {
        return false;
    }
    parts.iter().all(|p| {
        !p.is_empty()
            && p.chars().all(|c| c.is_ascii_digit())
            && (p.len() == 1 || !p.starts_with('0'))
    })
}

pub fn is_iso8601(value: &str) -> bool {
    if value.len() < 10 {
        return false;
    }
    let bytes = value.as_bytes();
    let date_ok = bytes[0..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(u8::is_ascii_digit);
    if !date_ok {
        return false;
    }
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return false;
    }
    if value.len() == 10 {
        return true;
    }
    matches!(bytes[10], b'T' | b't' | b' ') && is_rfc3339_time(&value[11..])
}

pub fn is_rfc3339(value: &str) -> bool {
    value.len() >= 20 && is_iso8601(value) && (value.contains('T') || value.contains('t'))
}

fn is_rfc3339_time(time: &str) -> bool {
    if time.len() < 8 {
        return false;
    }
    let b = time.as_bytes();
    let hms = b[0..2].iter().all(u8::is_ascii_digit)
        && b[2] == b':'
        && b[3..5].iter().all(u8::is_ascii_digit)
        && b[5] == b':'
        && b[6..8].iter().all(u8::is_ascii_digit);
    if !hms {
        return false;
    }
    let hour: u32 = time[0..2].parse().unwrap_or(99);
    let min: u32 = time[3..5].parse().unwrap_or(99);
    let sec: u32 = time[6..8].parse().unwrap_or(99);
    hour <= 23 && min <= 59 && sec <= 60
}

pub fn is_military_time(value: &str) -> bool {
    let Some((hh, mm)) = value.split_once(':') else {
        return false;
    };
    hh.len() == 2
        && mm.len() == 2
        && hh.parse::<u32>().is_ok_and(|h| h <= 23)
        && mm.parse::<u32>().is_ok_and(|m| m <= 59)
}

pub fn is_credit_card(value: &str) -> bool {
    let digits: Vec<u32> = value
        .chars()
        .filter(|c| !matches!(c, ' ' | '-'))
        .filter_map(|c| c.to_digit(10))
        .collect();
    if digits.len() < 13 || digits.len() > 19 {
        return false;
    }
    // Check no stray non-digit characters were dropped
    let clean_len = value.chars().filter(|c| !matches!(c, ' ' | '-')).count();
    if clean_len != digits.len() {
        return false;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| {
            if i % 2 == 1 {
                let dbl = d * 2;
                if dbl > 9 { dbl - 9 } else { dbl }
            } else {
                d
            }
        })
        .sum();
    sum % 10 == 0
}

pub fn is_iban(value: &str) -> bool {
    let clean: String = value.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.len() < 15 || clean.len() > 34 {
        return false;
    }
    let bytes = clean.as_bytes();
    if !bytes[0].is_ascii_uppercase()
        || !bytes[1].is_ascii_uppercase()
        || !bytes[2].is_ascii_digit()
        || !bytes[3].is_ascii_digit()
        || !clean.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return false;
    }
    let rearranged = format!("{}{}", &clean[4..], &clean[..4]);
    let mut rem = 0u32;
    for ch in rearranged.chars() {
        if let Some(d) = ch.to_digit(10) {
            rem = (rem * 10 + d) % 97;
        } else {
            let val = (ch.to_ascii_uppercase() as u32) - ('A' as u32) + 10;
            rem = (rem * 100 + val) % 97;
        }
    }
    rem == 1
}

pub fn is_ean(value: &str) -> bool {
    if !matches!(value.len(), 8 | 13 | 14) || !value.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let digits: Vec<u32> = value.chars().filter_map(|c| c.to_digit(10)).collect();
    let check = *digits.last().unwrap_or(&0);
    let sum: u32 = digits[..digits.len() - 1]
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| if i % 2 == 0 { d * 3 } else { d })
        .sum();
    (10 - (sum % 10)) % 10 == check
}

pub fn is_isbn(value: &str, version: Option<u8>) -> bool {
    let clean: String = value.chars().filter(|c| !matches!(c, '-' | ' ')).collect();
    let check_10 = || -> bool {
        if clean.len() != 10 {
            return false;
        }
        let mut sum = 0u32;
        for (i, ch) in clean.chars().enumerate() {
            let val = if i == 9 && (ch == 'X' || ch == 'x') {
                10
            } else if let Some(d) = ch.to_digit(10) {
                d
            } else {
                return false;
            };
            sum += (10 - i as u32) * val;
        }
        sum % 11 == 0
    };
    let check_13 = || -> bool {
        clean.len() == 13 && (clean.starts_with("978") || clean.starts_with("979")) && is_ean(&clean)
    };
    match version {
        Some(10) => check_10(),
        Some(13) => check_13(),
        None => check_10() || check_13(),
        _ => false,
    }
}

pub fn is_issn(value: &str) -> bool {
    let clean: String = value.chars().filter(|c| *c != '-').collect();
    if clean.len() != 8 {
        return false;
    }
    let mut sum = 0u32;
    for (i, ch) in clean.chars().enumerate() {
        let val = if i == 7 && (ch == 'X' || ch == 'x') {
            10
        } else if let Some(d) = ch.to_digit(10) {
            d
        } else {
            return false;
        };
        sum += (8 - i as u32) * val;
    }
    sum % 11 == 0
}

pub fn is_isin(value: &str) -> bool {
    value.len() == 12
        && value[..2].chars().all(|c| c.is_ascii_uppercase())
        && value[2..11].chars().all(|c| c.is_ascii_alphanumeric())
        && value[11..].chars().all(|c| c.is_ascii_digit())
}

pub fn is_bic(value: &str) -> bool {
    matches!(value.len(), 8 | 11)
        && value[..6].chars().all(|c| c.is_ascii_alphabetic())
        && value[6..].chars().all(|c| c.is_ascii_alphanumeric())
}

pub fn is_strong_password(
    value: &str,
    min_len: usize,
    min_lower: usize,
    min_upper: usize,
    min_numbers: usize,
    min_symbols: usize,
) -> bool {
    let lower = value.chars().filter(|c| c.is_lowercase()).count();
    let upper = value.chars().filter(|c| c.is_uppercase()).count();
    let nums = value.chars().filter(|c| c.is_ascii_digit()).count();
    let syms = value
        .chars()
        .filter(|c| !c.is_alphanumeric() && !c.is_whitespace())
        .count();
    value.chars().count() >= min_len
        && lower >= min_lower
        && upper >= min_upper
        && nums >= min_numbers
        && syms >= min_symbols
}

pub fn is_mongo_id(value: &str) -> bool {
    value.len() == 24 && value.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn is_data_uri(value: &str) -> bool {
    value.starts_with("data:") && value.contains(',')
}

pub fn is_mime_type(value: &str) -> bool {
    let Some((t, sub)) = value.split_once('/') else {
        return false;
    };
    !t.is_empty()
        && !sub.is_empty()
        && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && sub
            .split(';')
            .next()
            .unwrap_or("")
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '+' | '*'))
}

pub fn is_phone_number(value: &str) -> bool {
    let s = value.trim();
    if !s.starts_with('+') {
        return false;
    }
    let digits: String = s[1..]
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '(' | ')'))
        .collect();
    (7..=15).contains(&digits.len()) && digits.chars().all(|c| c.is_ascii_digit())
}

pub fn is_postal_code(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 12
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '-')
}

pub fn is_btc_address(value: &str) -> bool {
    if value.starts_with("bc1") || value.starts_with("tb1") {
        (14..=74).contains(&value.len()) && value.chars().all(|c| c.is_ascii_alphanumeric())
    } else if value.starts_with('1') || value.starts_with('3') {
        (26..=35).contains(&value.len()) && is_base58(value)
    } else {
        false
    }
}

pub fn is_ethereum_address(value: &str) -> bool {
    value.len() == 42
        && (value.starts_with("0x") || value.starts_with("0X"))
        && value[2..].chars().all(|c| c.is_ascii_hexdigit())
}

pub fn is_firebase_push_id(value: &str) -> bool {
    value.len() == 20
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn is_magnet_uri(value: &str) -> bool {
    value.starts_with("magnet:?") && value.contains("xt=urn:")
}

pub fn is_iso31661_alpha2(value: &str) -> bool {
    value.len() == 2 && value.chars().all(|c| c.is_ascii_uppercase())
}

pub fn is_iso31661_alpha3(value: &str) -> bool {
    value.len() == 3 && value.chars().all(|c| c.is_ascii_uppercase())
}

pub fn is_iso31661_numeric(value: &str) -> bool {
    value.len() == 3 && value.chars().all(|c| c.is_ascii_digit())
}

pub fn is_iso4217_currency_code(value: &str) -> bool {
    value.len() == 3 && value.chars().all(|c| c.is_ascii_uppercase())
}

// ============================================================================
// Array validators
// ============================================================================

pub fn array_contains(value: &Value, values: &[Value]) -> bool {
    let Some(arr) = value.as_array() else {
        return false;
    };
    values.iter().all(|needed| arr.contains(needed))
}

pub fn array_not_contains(value: &Value, values: &[Value]) -> bool {
    let Some(arr) = value.as_array() else {
        return false;
    };
    values.iter().all(|forbidden| !arr.contains(forbidden))
}

pub fn array_not_empty(value: &Value) -> bool {
    value.as_array().is_some_and(|arr| !arr.is_empty())
}

pub fn array_min_size(value: &Value, min_size: usize) -> bool {
    value.as_array().is_some_and(|arr| arr.len() >= min_size)
}

pub fn array_max_size(value: &Value, max_size: usize) -> bool {
    value.as_array().is_some_and(|arr| arr.len() <= max_size)
}

pub fn array_unique(value: &Value) -> bool {
    let Some(arr) = value.as_array() else {
        return false;
    };
    let mut seen = HashSet::new();
    arr.iter()
        .all(|item| seen.insert(serde_json::to_string(item).unwrap_or_default()))
}

// ============================================================================
// Object validators
// ============================================================================

pub fn is_not_empty_object(value: &Value) -> bool {
    value.as_object().is_some_and(|obj| !obj.is_empty())
}
