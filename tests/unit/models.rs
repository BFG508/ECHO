//! Payload validation.
use axum::http::{HeaderMap, header};
use echo_server::{
    error::ApiError,
    models::{EXPIRATIONS, NewEcho, access_token_hash, is_echo_id, parse_object},
};
use proptest::prelude::*;
use serde_json::{Value, json};

fn valid() -> Value {
    json!({
        "id": "A".repeat(22),
        "ciphertext": "B".repeat(24),
        "iv": "C".repeat(16),
        "accessTokenHash": "D".repeat(43),
        "burnAfterReading": true,
        "expiresInSeconds": 3600,
    })
}

fn create(value: &Value) -> Result<NewEcho, ApiError> {
    NewEcho::from_json(value.as_object().unwrap(), 100_000)
}

fn with(field: &str, value: Value) -> Value {
    let mut body = valid();
    body[field] = value;
    body
}

#[test]
fn valid_payload_is_accepted() {
    assert_eq!(create(&valid()).unwrap().expires_in_seconds, 3600);
    for seconds in EXPIRATIONS {
        assert!(create(&with("expiresInSeconds", json!(seconds))).is_ok());
    }
}

#[test]
fn failed_reveal_limit_is_optional_and_bounded() {
    assert_eq!(create(&valid()).unwrap().max_failed_reveals, None);
    for limit in [1, 5, 10] {
        assert_eq!(
            create(&with("maxFailedReveals", json!(limit)))
                .unwrap()
                .max_failed_reveals,
            Some(limit)
        );
    }
    for value in [
        Value::Null,
        json!(0),
        json!(11),
        json!(-1),
        json!(2.5),
        json!("5"),
        json!(true),
        json!([5]),
    ] {
        assert!(
            matches!(
                create(&with("maxFailedReveals", value.clone())),
                Err(ApiError::InvalidField("maxFailedReveals"))
            ),
            "maxFailedReveals = {value}"
        );
    }
}

#[test]
fn invalid_values_name_the_offending_field() {
    let scalars = [
        Value::Null,
        json!(false),
        json!(0),
        json!(-1),
        json!(1.5),
        json!([]),
        json!(["nested"]),
        json!({}),
        json!(""),
    ];
    for field in [
        "id",
        "ciphertext",
        "iv",
        "accessTokenHash",
        "expiresInSeconds",
    ] {
        for value in &scalars {
            assert!(
                matches!(create(&with(field, value.clone())), Err(ApiError::InvalidField(name)) if name == field),
                "{field} = {value}"
            );
        }
    }
    for value in [
        json!(1),
        json!("true"),
        Value::Null,
        json!([]),
        json!({ "a": 1 }),
    ] {
        assert!(matches!(
            create(&with("burnAfterReading", value)),
            Err(ApiError::InvalidField("burnAfterReading"))
        ));
    }
    for value in [json!(42), json!(3600.0), json!("3600"), json!(604_801)] {
        assert!(create(&with("expiresInSeconds", value)).is_err());
    }
}

#[test]
fn unknown_and_missing_fields_are_rejected() {
    assert!(matches!(
        create(&with("extra", json!(1))),
        Err(ApiError::UnexpectedField)
    ));
    for field in valid().as_object().unwrap().keys() {
        let mut body = valid();
        body.as_object_mut().unwrap().remove(field);
        assert!(create(&body).is_err(), "{field}");
    }
}

#[test]
fn hostile_identifiers_are_rejected() {
    for id in [
        "",
        "../etc/passwd",
        "<script>",
        "AA AA",
        "🔥",
        "' OR 1=1 --AAAAAAAAAAA",
    ] {
        assert!(!is_echo_id(id), "{id}");
    }
    assert!(!is_echo_id(&"A".repeat(1000)));
    // PHP's `$` anchor tolerated one trailing newline.
    assert!(!is_echo_id(&format!("{}\n", "A".repeat(22))));
    for (length, accepted) in [(19, false), (20, true), (32, true), (33, false)] {
        assert_eq!(is_echo_id(&"a".repeat(length)), accepted);
    }
}

#[test]
fn ciphertext_length_is_bounded() {
    for (length, accepted) in [(23, false), (24, true), (100_000, true), (100_001, false)] {
        let body = with("ciphertext", json!("B".repeat(length)));
        assert_eq!(create(&body).is_ok(), accepted, "{length}");
    }
}

#[test]
fn access_token_is_hashed_and_must_be_canonical() {
    let hash =
        |token: &str| access_token_hash(json!({ "accessToken": token }).as_object().unwrap());
    assert_eq!(
        hash(&"A".repeat(43)).unwrap(),
        "Zmh6rfhivXdsj8GLjp-OIAiXFIVu4jOzkCpZHQ1fKSU",
        "SHA-256 of 32 zero bytes"
    );
    // Same 32 bytes with a stray trailing bit.
    assert!(matches!(
        hash(&format!("{}B", "A".repeat(42))),
        Err(ApiError::EchoNotFound)
    ));
    assert!(matches!(
        hash(&"A".repeat(42)),
        Err(ApiError::InvalidField("accessToken"))
    ));
}

proptest! {
    #[test]
    fn arbitrary_bodies_never_panic(body in proptest::collection::vec(any::<u8>(), 0..256)) {
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
        if let Ok(object) = parse_object(&headers, &body) {
            let _ = NewEcho::from_json(&object, 100_000);
            let _ = access_token_hash(&object);
        }
    }

    #[test]
    fn accepted_strings_stay_in_the_alphabet(id in "\\PC{18,34}") {
        if create(&with("id", json!(id))).is_ok() {
            prop_assert!(id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
            prop_assert!((20..=32).contains(&id.len()));
        }
    }
}
