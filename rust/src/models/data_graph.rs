use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "data_graph")]
pub struct DataGraph {
    pub id: i64,
    pub kind: String,
    pub key: String,
    pub value: Option<String>,
    #[default]
    pub storage_strength: f64,
    #[default]
    pub retrieval_weight: f64,
    #[default]
    pub salience_score: f64,
    #[default]
    pub evidence_count: i64,
    #[default]
    pub first_seen_at: Timestamp,
    #[default]
    pub last_confirmed_at: Timestamp,
    pub last_accessed_at: Option<Timestamp>,
    pub source: Option<String>,
    pub deleted_at: Option<Timestamp>,
    #[default]
    pub active: bool,
    pub indexed_at: Option<Timestamp>,
    pub valid_from: Option<Timestamp>,
    pub valid_to: Option<Timestamp>,
}
