use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "settings")]
pub struct AppSetting {
    pub id: i64,
    pub key: String,
    pub value: Option<String>,
    #[default]
    pub value_type: String,
    pub description: Option<String>,
    #[default]
    pub is_sensitive: bool,
    pub encrypted_value: Option<Vec<u8>>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
