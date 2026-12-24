use std::cmp::Ordering;

use serde_json::Value;

use super::ApiError;

pub(super) fn finish(sources: &mut Value, limit: i64) -> Result<(), ApiError> {
    let records = sources
        .as_array_mut()
        .ok_or_else(|| ApiError::internal("read source credits"))?;
    // The SQL bound counts minified bytes. Match jsonb's value order and
    // include its comma/colon spaces when applying the public copy limit.
    records.sort_by(compare);
    records.dedup_by(|a, b| compare(a, b).is_eq());
    let size = records.iter().try_fold(0usize, |size, record| {
        let bytes =
            serde_json::to_vec(record).map_err(ApiError::internal_cause("size source credits"))?;
        Ok::<_, ApiError>(size + bytes.len() + separator_spaces(record))
    })?;
    if i64::try_from(size).map_or(true, |size| size > limit) {
        return Err(ApiError::size_limit());
    }
    Ok(())
}

fn separator_spaces(value: &Value) -> usize {
    match value {
        Value::Array(values) => {
            values.len().saturating_sub(1) + values.iter().map(separator_spaces).sum::<usize>()
        }
        Value::Object(values) => {
            values.len()
                + values.len().saturating_sub(1)
                + values.values().map(separator_spaces).sum::<usize>()
        }
        _ => 0,
    }
}

fn compare(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => a.len().cmp(&b.len()).then_with(|| {
            a.iter()
                .zip(b)
                .map(|(a, b)| compare(a, b))
                .find(|order| !order.is_eq())
                .unwrap_or(Ordering::Equal)
        }),
        (Value::Object(a), Value::Object(b)) => a.len().cmp(&b.len()).then_with(|| {
            // jsonb's object entries are visited in key-byte-length order.
            let ordered = |map: &serde_json::Map<String, Value>| {
                let mut keys: Vec<_> = map.keys().cloned().collect();
                keys.sort_unstable_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
                keys
            };
            ordered(a)
                .into_iter()
                .zip(ordered(b))
                .map(|(ka, kb)| ka.cmp(&kb).then_with(|| compare(&a[&ka], &b[&kb])))
                .find(|order| !order.is_eq())
                .unwrap_or(Ordering::Equal)
        }),
        (Value::String(a), Value::String(b)) => a.cmp(b),
        (Value::Number(a), Value::Number(b)) => {
            match (a.as_i64(), b.as_i64(), a.as_u64(), b.as_u64()) {
                (Some(a), Some(b), _, _) => a.cmp(&b),
                (_, _, Some(a), Some(b)) => a.cmp(&b),
                _ => a
                    .as_f64()
                    .partial_cmp(&b.as_f64())
                    .unwrap_or(Ordering::Equal),
            }
        }
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        _ => rank(a).cmp(&rank(b)),
    }
}

fn rank(v: &Value) -> u8 {
    match v {
        Value::Null => 0,
        Value::String(_) => 1,
        Value::Number(_) => 2,
        Value::Bool(_) => 3,
        Value::Array(_) => 4,
        Value::Object(_) => 5,
    }
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use serde_json::json;

    use super::finish;

    #[test]
    fn canonical_credit_order_keeps_nested_values_and_discards_exact_duplicates() {
        let wide = u64::MAX;
        let mut credits = json!([
            {"runs": [2], "tool": "B"}, [2], [1], [1], [1, 2], 2.5, 2,
            true, false, wide, wide - 1, "", null, {"runs": [1], "tool": "A"}
        ]);
        finish(&mut credits, 1024).unwrap();
        assert_eq!(
            credits,
            json!([
                null, "", 2, 2.5, wide - 1, wide, false, true, [1], [2], [1, 2],
                {"runs": [1], "tool": "A"}, {"runs": [2], "tool": "B"}
            ])
        );
    }

    #[test]
    fn counts_nested_jsonb_separators_before_accepting_a_credit_at_the_limit() {
        // PostgreSQL renders {"inputs": [1, true]} as 21 bytes, not the
        // shorter minified text that SQLite returned.
        let mut credit = json!([{"inputs": [1, true]}]);
        finish(&mut credit, 21).unwrap();
        assert_eq!(
            finish(&mut credit, 20).unwrap_err().0,
            StatusCode::PAYLOAD_TOO_LARGE
        );
    }
}
