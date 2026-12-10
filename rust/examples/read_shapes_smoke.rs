// hand-run proof, scratch only: v1's chips() trim over one stored params column.
use app::models::tool_calls::trimmed_params;

fn main() {
    let raw = r#"{"command":"ls -la /tmp","path":"/tmp","extra":"drop"}"#;
    for fields in [
        vec!["command".to_string(), "path".to_string()],
        vec!["command".to_string(), "missing".to_string()],
        Vec::new(),
    ] {
        println!(
            "fields {:?} -> {}",
            fields,
            trimmed_params(Some(raw), &fields)
        );
    }
    println!(
        "NULL column -> {}",
        trimmed_params(None, &["command".to_string()])
    );
    println!(
        "not JSON -> {}",
        trimmed_params(Some("bare text"), &["command".to_string()])
    );
}
