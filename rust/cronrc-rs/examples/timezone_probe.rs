use std::io::{self, BufRead};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for line in io::stdin().lock().lines() {
        let schedule: String = serde_json::from_str(&line?)?;
        let result = match cronrc_rs::port::describe(schedule) {
            Ok(value) => serde_json::json!({"ok": value}),
            Err(error) => serde_json::json!({"error": error}),
        };
        println!("{result}");
    }
    Ok(())
}
