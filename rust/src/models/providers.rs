use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "providers")]
pub struct Provider {
    pub id: i64,
    pub name: String,
    pub platform: String,
    pub model: String,
    pub host: Option<String>,
    pub api_key: Option<Vec<u8>>,
    pub dimensions: Option<i64>,
    #[default]
    pub timeout: Option<i64>,
    #[default]
    pub supports_vision: Option<bool>,
    pub context_window: Option<i64>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
