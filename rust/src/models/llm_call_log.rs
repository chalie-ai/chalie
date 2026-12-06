use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "llm_call_log")]
pub struct LlmCallLog {
    pub id: i64,
    #[default]
    pub r#type: String,
    pub provider: String,
    pub model: String,
    pub channel: Option<String>,
    #[default]
    pub tokens_input: i64,
    #[default]
    pub tokens_output: i64,
    #[default]
    pub tokens_cache_read: i64,
    #[default]
    pub tokens_cache_create: i64,
    #[default]
    pub tokens_thinking: i64,
    #[default]
    pub latency_ms: i64,
    pub prefill_ms: Option<f64>,
    pub decode_ms: Option<f64>,
    pub created_at: Timestamp,
}
