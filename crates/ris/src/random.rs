//! What `ris` takes from the operating system's random source as text.

/// 128 bits from the operating system's random source, as 32 lowercase
/// hex digits: a value nothing outside this process can know before it
/// is drawn. Each caller says in its own words what a failure means.
pub fn hex128() -> Result<String, getrandom::Error> {
    Ok(format!(
        "{:016x}{:016x}",
        getrandom::u64()?,
        getrandom::u64()?
    ))
}

#[cfg(test)]
#[path = "tests/random.rs"]
mod tests;
