use c_bus_4000g::CBus4000G;

fn main() -> std::process::ExitCode {
    craft_host::run::<CBus4000G>()
}
