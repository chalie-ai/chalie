use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "vault_secrets")]
pub struct VaultSecret {
    pub id: i64,
    pub scope: String,
    pub scope_ref: String,
    pub encrypted_value: Vec<u8>,
    pub nonce: Vec<u8>,
    #[default]
    pub migrated_from_fernet: Option<bool>,
    pub created_at: Option<Timestamp>,
}
