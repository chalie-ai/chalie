//! v1: `backend/api/request/projects.py` — pass 1B shape only, no behaviour.

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ProjectRequest {
    pub name: Option<String>,
    pub colour: Option<String>,
}
