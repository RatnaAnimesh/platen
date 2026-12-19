mod cli;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(done) = cli::run(&args) {
        std::process::exit(done.unwrap_or_else(|e| {
            eprintln!("platen: {e}");
            2
        }));
    }
}
