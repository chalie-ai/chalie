#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ArtifactRequest {
    #[validate(required, one_of("private", "public"))]
    pub visibility: String,
}
