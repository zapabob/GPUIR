pub fn choose(a: u32, b: u32) -> u32 {
    if a < b { b - a } else { a + b * 3 }
}
