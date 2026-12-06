use laravel::auth::RememberToken;
use laravel::hash::PasswordHash;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "users")]
pub struct User {
    pub id: i64,
    pub username: String,
    #[serde(skip)]
    pub password_hash: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub created_at: Option<Timestamp>,
}
