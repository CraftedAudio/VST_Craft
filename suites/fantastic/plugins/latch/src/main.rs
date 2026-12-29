use latch::Latch;

fn main() -> std::process::ExitCode {
    craft_host::run::<Latch>()
}
