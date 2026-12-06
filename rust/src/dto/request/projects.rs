#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ProjectRequest {
    pub name: Option<String>,
    pub colour: Option<String>,
}
