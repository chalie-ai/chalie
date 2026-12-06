use laravel::model::model;

#[model(table = "voice_transcript")]
pub struct VoiceTranscript {
    #[key]
    pub transcript_id: i64,
    pub file_path: Option<String>,
}
