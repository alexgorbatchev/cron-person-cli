fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("state path required")?;
    let store = store_rs::store::Store::new(path)?;
    assert!(store.list()?.is_empty());
    Ok(())
}
