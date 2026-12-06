fn main() {
    println!("cargo::rerun-if-changed=database/migrations");
    println!("cargo::rerun-if-changed=database/seeders");
    println!("cargo::rerun-if-changed=database/schema");
    println!("cargo::rerun-if-changed=build.rs");
}
