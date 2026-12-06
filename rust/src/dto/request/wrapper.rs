use serde_json::Value;

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct WrapperCreate {
    #[validate(min_length(1), max_length(200))]
    pub name: String,
    pub metadata: Value,
}
