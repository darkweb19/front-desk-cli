mod controller;

slint::include_modules!();

fn main() -> Result<(), Box<dyn std::error::Error>> {
    controller::run()
}
