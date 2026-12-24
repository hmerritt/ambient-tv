fn main() -> Result<(), &'static str> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("Missing configuration path")?;
    let config: data::Config = if path == "-" {
        serde_json::from_reader(std::io::stdin().lock())
    } else {
        let file = std::fs::File::open(path).map_err(|_| "Missing release configuration")?;
        serde_json::from_reader(std::io::BufReader::new(file))
    }
    .map_err(|_| "Cannot parse release configuration")?;
    config.validate_release()
}
