#![no_std]

macro_rules! bits {
    ($name:ident,$t:ty) => {
        pub mod $name {
            #[inline(never)]
            pub fn left(x: $t, k: u32) -> $t {
                x.rotate_left(k)
            }
            #[inline(never)]
            pub fn right(x: $t, k: u32) -> $t {
                x.rotate_right(k)
            }
            #[inline(never)]
            pub fn swap(x: $t) -> $t {
                x.swap_bytes()
            }
            #[inline(never)]
            pub fn reverse(x: $t) -> $t {
                x.reverse_bits()
            }
            #[inline(never)]
            pub fn leading(x: $t) -> u32 {
                x.leading_zeros()
            }
            #[inline(never)]
            pub fn trailing(x: $t) -> u32 {
                x.trailing_zeros()
            }
            #[inline(never)]
            pub fn ones(x: $t) -> u32 {
                x.count_ones()
            }
            #[inline(never)]
            pub fn chain(a: $t, b: $t, k: u32) -> $t {
                let x = a.rotate_left(b.leading_zeros()) ^ b.rotate_right(k);
                x.reverse_bits()
                    .wrapping_add(a.swap_bytes())
                    .rotate_left(65)
            }
        }
    };
}
bits!(unsigned, u128);
bits!(signed, i128);
