#[repr(C)]
pub struct Pair {
    pub left: u32,
    pub right: u32,
}

#[inline(never)]
pub fn apply(pair: &mut Pair, input: &[u32]) -> u32 {
    let mut i = 0;
    while i < input.len() {
        pair.left += input[i];
        pair.right ^= input[i];
        i += 1;
    }
    pair.left ^ pair.right
}

#[inline(never)]
pub fn replace(data: &mut [u32], index: usize, value: u32) -> u32 {
    let old = data[index];
    data[index] = value;
    old
}
