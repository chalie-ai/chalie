use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "auth_sessions")]
pub struct AuthSession {
    #[key]
    pub token: String,
    pub created_at: Timestamp,
    pub expires_at: Timestamp,
}
