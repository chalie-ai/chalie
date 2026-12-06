use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "memory_graph")]
pub struct MemoryGraph {
    pub id: i64,
    pub created_at: Timestamp,
    #[default]
    pub last_updated_at: Timestamp,
    pub subject: String,
    pub contents: String,
    #[default]
    pub sourced_from: db::Json<Vec<String>>,
    pub indexed_at: Option<Timestamp>,
}
