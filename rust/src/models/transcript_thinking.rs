use laravel::model::model;

#[model(table = "transcript_thinking")]
pub struct TranscriptThinking {
    pub id: i64,
    pub transcript_id: i64,
    pub thinking_trace: String,
    pub duration_ms: i64,
    pub tokens: i64,
}
