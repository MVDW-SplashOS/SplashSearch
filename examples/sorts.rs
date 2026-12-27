//! Makes `data/sorts.bin`: the directions of the words of `tags::sorts`.
//! `cargo run --release --example sorts` (after the first time: a file of the
//! right length has to be there to build this).
fn main() {
    let reader = splash_search::serve::reader().unwrap();
    let all: Vec<u8> = splash_search::tags::sorts().flat_map(|w| reader.way(w).unwrap()).flat_map(f32::to_le_bytes).collect();
    std::fs::write("data/sorts.bin", all).unwrap();
}
