//! v1: `backend/api/request/wrapper.py` — pass 1B shape only, no behaviour.

use serde_json::Value;

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct WrapperCreate {
    #[validate(min_length(1), max_length(200))]
    pub name: String,
    pub metadata: Value,
}
