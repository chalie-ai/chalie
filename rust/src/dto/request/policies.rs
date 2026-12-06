//! v1: `backend/api/request/policies.py` — pass 1B shape only, no behaviour.

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct PolicyUpsertRequest {
    #[validate(required)]
    pub channel: String,
    #[validate(min_length(1), max_length(200))]
    pub permission: String,
    #[validate(required)]
    pub setting: String,
}
