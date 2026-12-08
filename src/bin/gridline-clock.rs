use gridline::clock::{ClockMode, run};

fn main() -> anyhow::Result<()> {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let mode = match arguments.as_slice() {
        [] => ClockMode::Digital,
        [argument] if argument == "--digital" => ClockMode::Digital,
        [argument] if argument == "--analog" => ClockMode::Analog,
        [argument] if argument == "--help" || argument == "-h" => {
            println!(
                "gridline-clock [--digital|--analog]\nUTC clock. D digital, A analog, Tab switch, Q/Esc quit."
            );

            return Ok(());
        }

        _ => anyhow::bail!("Usage: gridline-clock [--digital|--analog|--help]"),
    };

    run(mode)
}
