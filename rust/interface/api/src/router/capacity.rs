use hermes_core_routing::capacity::{CapacityLimits, CAPACITY_KEYS, CAPACITY_MAX_INTEGER};
use hermes_router_platform::error::GatewayError;
use serde_json::Value;

pub(crate) fn capacity_limits(config: &Value) -> Result<CapacityLimits, GatewayError> {
    let object = config.as_object().ok_or_else(|| {
        GatewayError::bad_request("config must be a JSON object")
            .with_code("invalid_instance_config")
    })?;
    let mut values = [0; 3];
    for (index, key) in CAPACITY_KEYS.iter().enumerate() {
        if let Some(value) = object.get(*key) {
            values[index] = value
                .as_u64()
                .filter(|value| *value <= CAPACITY_MAX_INTEGER)
                .ok_or_else(|| {
                    GatewayError::bad_request(&format!(
                        "config key '{key}' must be a non-negative safe integer"
                    ))
                    .with_code("invalid_instance_config")
                })?;
        }
    }
    Ok(CapacityLimits {
        max_concurrency: values[0],
        max_concurrency_per_credential: values[1],
        credential_cooldown_secs: values[2],
    })
}

pub(crate) fn without_capacity(mut config: Value) -> Value {
    if let Some(object) = config.as_object_mut() {
        for key in CAPACITY_KEYS {
            object.remove(key);
        }
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn capacity_values_are_strict_and_driver_fields_stay_orthogonal() {
        assert_eq!(
            capacity_limits(&json!({})).unwrap(),
            CapacityLimits::default()
        );
        assert_eq!(
            capacity_limits(&json!({"max_concurrency": 0})).unwrap(),
            CapacityLimits::default()
        );
        for value in [
            json!(-1),
            json!(1.5),
            json!("2"),
            json!(true),
            Value::Null,
            json!([]),
            json!({}),
            json!(9_007_199_254_740_992u64),
        ] {
            for key in CAPACITY_KEYS {
                let mut config = json!({});
                config[key] = value.clone();
                assert!(capacity_limits(&config).is_err(), "{key}: {value}");
            }
        }
        let config = json!({"max_concurrency": 500, "max_concurrency_per_credential": 2, "credential_cooldown_secs": 10, "website": "https://example.com", "region": "cn"});
        let limits = capacity_limits(&config).unwrap();
        assert_eq!(limits.max_concurrency, 500);
        assert_eq!(limits.max_concurrency_per_credential, 2);
        assert_eq!(
            without_capacity(config),
            json!({"website": "https://example.com", "region": "cn"})
        );
    }
}
