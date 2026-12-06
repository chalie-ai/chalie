use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "emails_sent")]
pub struct EmailSent {
    pub id: i64,
    pub key: String,
    #[default]
    pub value: Timestamp,
}
