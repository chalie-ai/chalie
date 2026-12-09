use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "llm_call_log")]
pub struct LlmCallLog {
    pub id: i64,
    pub provider: String,
    pub model: String,
    #[default]
    pub tokens_input: i64,
    #[default]
    pub tokens_output: i64,
    #[default]
    pub tokens_cache: i64,
    pub created_at: Timestamp,
}
