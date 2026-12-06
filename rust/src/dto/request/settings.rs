//! v1: `backend/api/request/settings.py` — pass 1B shape only, no behaviour.

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct PersonalityRequest {
    #[serde(rename = "tuple")]
    #[validate(min_length(5), max_length(5), min_value(-2), max_value(2))]
    pub tuple_: Vec<i64>,
}
