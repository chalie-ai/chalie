use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "memories")]
pub struct Memory {
    pub id: i64,
    pub happened_on: String,
    pub line: String,
    pub body: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

// memory_keywords and memory_links are composite-primary-key join tables the
// framework cannot express (filed gap #18), so they are reached with
// hand-written SQL. The exact statements are in plan/memory-tip-v4.md section 7.
