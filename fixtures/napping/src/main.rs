//! Sleeps, and says how long it took. The shape of every retry-with-backoff loop.

fn main() {
    let ms: u64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(100);
    println!("sleeping {ms}ms");
    let before = std::time::Instant::now();
    std::thread::sleep(std::time::Duration::from_millis(ms));
    println!("woke after {}ms", before.elapsed().as_millis());
}
