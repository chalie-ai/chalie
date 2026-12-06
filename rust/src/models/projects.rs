use laravel::model::model;

#[model(table = "projects")]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub colour: String,
}
