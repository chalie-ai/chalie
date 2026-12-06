use laravel::model::model;

#[model(table = "transcript_files")]
pub struct TranscriptFile {
    #[key]
    pub id: i64,
    pub transcript_id: i64,
    pub path: String,
}
