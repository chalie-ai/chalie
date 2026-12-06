use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "vault_config")]
pub struct VaultConfig {
    pub id: i64,
    pub kdf_salt: Vec<u8>,
    #[default]
    pub kdf_algorithm: String,
    #[default]
    pub kdf_iterations: i64,
    pub wrapped_dek: Vec<u8>,
    pub dek_nonce: Vec<u8>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
