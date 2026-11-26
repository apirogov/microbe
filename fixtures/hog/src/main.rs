//! Grows linear memory until it is refused. Proves the memory ceiling is enforced by the host,
//! not by the guest's good manners.

fn main() {
    let mut chunks: Vec<Vec<u8>> = Vec::new();
    loop {
        let mut chunk = vec![0u8; 8 << 20];
        // Touch it so the pages are real, not just reserved.
        chunk[0] = 1;
        let last = chunk.len() - 1;
        chunk[last] = 1;
        chunks.push(chunk);
        println!("allocated {} MiB", chunks.len() * 8);
    }
}
