//! v1: `backend/api/request/lists.py` — pass 1B shape only, no behaviour.

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ListRequest {
    #[validate(min_length(1), max_length(200))]
    pub name: Option<String>,
    pub list_type: Option<String>,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ItemRequest {
    #[validate(min_length(1), max_length(500))]
    pub content: Option<String>,
    pub checked: Option<bool>,
    pub position: Option<i64>,
}
