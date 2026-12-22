use std::process::Command;

use serde_json::Value;
use uuid::Uuid;

use tosmerl_server::{cli, openapi};

fn collect_strings<'a>(value: &'a Value, out: &mut Vec<&'a str>) {
    match value {
        Value::String(text) => out.push(text),
        Value::Array(items) => {
            for item in items {
                collect_strings(item, out);
            }
        }
        Value::Object(map) => {
            for item in map.values() {
                collect_strings(item, out);
            }
        }
        _ => {}
    }
}

fn collect_patterns<'a>(value: &'a Value, out: &mut Vec<&'a str>) {
    match value {
        Value::Array(items) => {
            for item in items {
                collect_patterns(item, out);
            }
        }
        Value::Object(map) => {
            if let Some(Value::String(pattern)) = map.get("pattern") {
                out.push(pattern);
            }
            for item in map.values() {
                collect_patterns(item, out);
            }
        }
        _ => {}
    }
}

fn assert_uuid_ids(value: &Value, pointer: &str) {
    match value {
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                assert_uuid_ids(item, &format!("{pointer}/{index}"));
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                let next = format!("{pointer}/{key}");
                if key == "id" {
                    if let Some(text) = item.as_str() {
                        Uuid::parse_str(text).unwrap_or_else(|_| {
                            panic!("id at {next} is not a UUID: {text}");
                        });
                    }
                }
                if key == "category_ids" {
                    if let Some(ids) = item.as_array() {
                        for (index, id) in ids.iter().enumerate() {
                            let text = id.as_str().unwrap_or_else(|| {
                                panic!("category_ids/{index} at {next} is not a string")
                            });
                            Uuid::parse_str(text).unwrap_or_else(|_| {
                                panic!("category_ids/{index} at {next} is not a UUID: {text}");
                            });
                        }
                    }
                }
                assert_uuid_ids(item, &next);
            }
        }
        _ => {}
    }
}

fn is_hex_64(value: &str) -> bool {
    value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit())
}

#[test]
fn openapi_document_is_complete_and_contains_no_real_tokens() {
    let spec = openapi::spec_value();
    assert_eq!(spec["openapi"], "3.1.0");
    assert_eq!(spec["info"]["title"], "TosMerl External User Data API");
    assert_eq!(spec["security"], serde_json::json!([{"bearerAuth": []}]));
    assert_eq!(
        spec["components"]["securitySchemes"]["bearerAuth"]["scheme"],
        "bearer"
    );

    let expected_operations = [
        ("/server", "get"),
        ("/me", "get"),
        ("/activities", "get"),
        ("/favorites", "get"),
        ("/favorites/{title_ref}", "put"),
        ("/favorites/{title_ref}", "delete"),
        ("/favorites/{title_ref}/categories", "put"),
        ("/categories", "get"),
        ("/categories", "post"),
        ("/categories/{id}", "patch"),
        ("/categories/{id}", "delete"),
        ("/progress", "get"),
        ("/progress", "put"),
        ("/progress/batch", "post"),
        ("/progress/{id}", "delete"),
    ];
    let methods = ["get", "post", "put", "patch", "delete"];
    let paths = spec["paths"].as_object().expect("paths object");
    let mut operation_count = 0;
    for (path, item) in paths {
        let object = item.as_object().expect("path item object");
        for method in object.keys() {
            if methods.contains(&method.as_str()) {
                operation_count += 1;
                assert!(
                    expected_operations
                        .iter()
                        .any(|(expected_path, expected_method)| {
                            expected_path == path && expected_method == method
                        }),
                    "unexpected operation {method} {path}"
                );
            }
        }
    }
    assert_eq!(operation_count, 15);
    for (path, method) in expected_operations {
        let operation = paths
            .get(path)
            .and_then(|item| item.get(method))
            .unwrap_or_else(|| panic!("missing operation {method} {path}"));

        // Every operation ships curl + JavaScript samples with placeholders,
        // auth headers and scope hints. List endpoints show pagination and
        // incremental sync; POST endpoints show idempotency keys.
        let samples = operation["x-codeSamples"]
            .as_array()
            .unwrap_or_else(|| panic!("x-codeSamples missing for {method} {path}"));
        assert!(samples.len() >= 2, "expected 2 samples for {method} {path}");
        let curl = samples
            .iter()
            .find(|sample| sample["lang"] == "curl")
            .unwrap_or_else(|| panic!("curl sample missing for {method} {path}"));
        let javascript = samples
            .iter()
            .find(|sample| sample["lang"] == "javascript")
            .unwrap_or_else(|| panic!("javascript sample missing for {method} {path}"));
        for sample in [curl, javascript] {
            assert!(!sample["label"].as_str().unwrap_or_default().is_empty());
            let source = sample["source"].as_str().expect("sample source");
            assert!(!source.trim().is_empty());
            assert!(
                source.contains("Authorization") && source.contains("Bearer"),
                "auth header missing in sample for {method} {path}"
            );
            let scopes = operation["x-required-scopes"]
                .as_array()
                .unwrap_or_else(|| panic!("x-required-scopes missing for {method} {path}"));
            for scope in scopes {
                let scope = scope.as_str().expect("scope string");
                assert!(
                    source.contains(scope),
                    "scope {scope} missing in sample for {method} {path}"
                );
            }
        }
        if matches!(
            (path, method),
            ("/favorites", "get") | ("/categories", "get") | ("/progress", "get")
        ) {
            for sample in [curl, javascript] {
                let source = sample["source"].as_str().unwrap();
                assert!(
                    source.contains("limit") && source.contains("updated_since"),
                    "pagination/updated_since missing in sample for {method} {path}"
                );
            }
        }
        if matches!(
            (path, method),
            ("/categories", "post") | ("/progress/batch", "post")
        ) {
            for sample in [curl, javascript] {
                let source = sample["source"].as_str().unwrap();
                assert!(
                    source.contains("Idempotency-Key"),
                    "idempotency header missing in sample for {method} {path}"
                );
            }
        }
    }

    assert_eq!(
        spec["paths"]["/favorites/{title_ref}"]["put"]["x-required-scopes"],
        serde_json::json!(["favorites:write"])
    );
    assert_eq!(
        spec["paths"]["/server"]["get"]["x-required-scopes"],
        serde_json::json!([])
    );
    assert_eq!(
        spec["paths"]["/progress"]["get"]["x-required-scopes"],
        serde_json::json!(["progress:read"])
    );
    assert_eq!(
        spec["paths"]["/activities"]["get"]["x-required-scopes"],
        serde_json::json!([])
    );
    let activities_description = spec["paths"]["/activities"]["get"]["description"]
        .as_str()
        .expect("activities description");
    assert!(activities_description.contains("any scope"));
    assert!(!activities_description.contains("at least one read scope"));
    assert!(activities_description.contains("write-only"));
    assert!(spec["paths"]["/progress/batch"]["post"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .any(|param| param["$ref"] == "#/components/parameters/IdempotencyKey"));
    assert_eq!(
        spec["components"]["schemas"]["ErrorEnvelope"]["required"],
        serde_json::json!(["error"])
    );
    assert_eq!(
        spec["components"]["schemas"]["Error"]["required"],
        serde_json::json!(["code", "message", "details"])
    );
    assert_eq!(
        spec["components"]["schemas"]["Scope"]["enum"],
        serde_json::json!([
            "profile:read",
            "favorites:read",
            "favorites:write",
            "categories:read",
            "categories:write",
            "progress:read",
            "progress:write"
        ])
    );

    // Category, progress, token and user IDs are UUID strings in actual
    // responses; schemas, path/query parameters and examples all agree.
    for pointer in [
        "/components/parameters/CategoryIdPath/schema/format",
        "/components/parameters/ProgressIdPath/schema/format",
        "/components/schemas/Favorite/properties/category_ids/items/format",
        "/components/schemas/FavoriteCategoriesInput/properties/category_ids/items/format",
        "/components/schemas/Category/properties/id/format",
        "/components/schemas/CategoryTombstone/properties/id/format",
        "/components/schemas/Progress/properties/id/format",
        "/components/schemas/ProgressTombstone/properties/id/format",
        "/components/schemas/MeResponse/properties/user/properties/id/format",
        "/components/schemas/MeResponse/properties/token/properties/id/format",
    ] {
        assert_eq!(
            spec.pointer(pointer),
            Some(&serde_json::json!("uuid")),
            "expected UUID format at {pointer}"
        );
    }
    let favorites_category_param = spec["paths"]["/favorites"]["get"]["parameters"]
        .as_array()
        .expect("favorites parameters")
        .iter()
        .find(|param| param["name"] == "category")
        .expect("category query parameter");
    assert_eq!(
        favorites_category_param["schema"]["format"],
        serde_json::json!("uuid")
    );

    let mut patterns = Vec::new();
    collect_patterns(&spec, &mut patterns);
    assert!(
        !patterns.contains(&"^[1-9][0-9]*$"),
        "numeric ID pattern remains in OpenAPI"
    );
    assert_uuid_ids(&spec, "");

    // No real token/secret shapes: token examples remain placeholders and no
    // 64-hex API client IDs or password hashes are embedded.
    let mut strings = Vec::new();
    collect_strings(&spec, &mut strings);
    for text in strings {
        assert!(!is_hex_64(text), "found a 64-hex secret-like string");
        assert!(
            !text.contains("$argon2id$"),
            "password hash leaked into OpenAPI"
        );
        if text.contains("tml_") {
            assert!(
                text.contains('<') || text.contains("..."),
                "token-shaped literal in OpenAPI: {text}"
            );
        }
    }
}

#[test]
fn openapi_cli_and_helpers_are_offline_and_identical() {
    let spec = openapi::spec_value();
    assert_eq!(cli::openapi::document(), spec);

    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tosmerl-server"))
        .arg("openapi")
        .current_dir(dir.path())
        .env_clear()
        .output()
        .expect("run openapi command");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 output");
    let emitted: Value = serde_json::from_str(&stdout).expect("valid JSON from openapi command");
    assert_eq!(emitted, spec);
    assert!(
        output.stderr.is_empty(),
        "openapi must not print logs to stderr"
    );
}
