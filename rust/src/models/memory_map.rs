use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "memory_map")]
pub struct MemoryMap {
    pub id: i64,
    pub created_at: Timestamp,
    #[default]
    pub generated_at: Timestamp,
    pub contents: String,
    #[default]
    pub source: String,
    #[default]
    pub cues: String,
    #[default]
    pub derived_from: db::Json<Vec<i64>>,
    #[default]
    pub sourced_from: db::Json<Vec<i64>>,
    #[default]
    pub iteration: i64,
    pub indexed_at: Option<Timestamp>,
}
