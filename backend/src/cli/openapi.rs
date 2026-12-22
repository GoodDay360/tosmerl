use serde_json::Value;

/// OpenAPI document for the external API. Offline: no config, database, or .env.
pub fn document() -> Value {
    crate::openapi::spec_value()
}

pub fn print_document() {
    let json = crate::openapi::spec_json();
    print!("{json}");
    if !json.ends_with('\n') {
        println!();
    }
}
