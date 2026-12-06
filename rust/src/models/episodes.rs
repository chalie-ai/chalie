use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "episodes")]
pub struct Episode {
    pub id: String,
    pub gist: String,
    pub salience: i64,
    pub channel: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub last_accessed_at: Option<Timestamp>,
    #[default]
    pub access_count: Option<i64>,
    pub deleted_at: Option<Timestamp>,
    #[default]
    pub transcript_ids: Option<db::Json<Vec<i64>>>,
    pub transcript_id_start: Option<i64>,
    pub transcript_id_end: Option<i64>,
    #[default]
    pub consolidated_from: Option<db::Json<Vec<String>>>,
    pub consolidated_into: Option<String>,
    #[default]
    pub retrieval_weight: Option<f64>,
    pub location_lat: Option<f64>,
    pub location_lon: Option<f64>,
    pub location_name: Option<String>,
    #[default]
    pub level: Option<i64>,
    pub last_relevant_at: Option<Timestamp>,
    pub tombstoned_at: Option<Timestamp>,
    pub facts_extracted_at: Option<Timestamp>,
    pub indexed_at: Option<Timestamp>,
}
