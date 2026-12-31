#![no_std]

macro_rules! narrow {
    ($module:ident, $t:ty) => {
        pub mod $module {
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
            pub fn widen(x: $t) -> i64 {
                x.reverse_bits() as i64
            }
            #[inline(never)]
            pub fn truncate(x: u64) -> $t {
                (x as $t).rotate_left(3)
            }
        }
    };
}
narrow!(byte, u8);
narrow!(signed_byte, i8);
narrow!(word, u16);
narrow!(signed_word, i16);

#[inline(never)]
pub fn extend_byte(x: i8) -> u32 {
    (x as u16).count_ones()
}

#[inline(never)]
pub fn rotate_left32(x: u32, k: u32) -> u32 {
    x.rotate_left(k)
}

#[inline(never)]
pub fn rotate_right32(x: i32, k: u32) -> i32 {
    x.rotate_right(k)
}

#[inline(never)]
pub fn swap_bytes32(x: u32) -> u32 {
    x.swap_bytes()
}

#[inline(never)]
pub fn leading_zeros32(x: i32) -> u32 {
    x.leading_zeros()
}

#[inline(never)]
pub fn trailing_zeros32(x: u32) -> u32 {
    x.trailing_zeros()
}

#[inline(never)]
pub fn count_ones32(x: i32) -> u32 {
    x.count_ones()
}

#[inline(never)]
pub fn reverse_bits32(x: u32) -> u32 {
    x.reverse_bits()
}

#[inline(never)]
pub fn rotate_left64(x: i64, k: u32) -> i64 {
    x.rotate_left(k)
}

#[inline(never)]
pub fn rotate_right64(x: u64, k: u32) -> u64 {
    x.rotate_right(k)
}

#[inline(never)]
pub fn swap_bytes64(x: i64) -> i64 {
    x.swap_bytes()
}

#[inline(never)]
pub fn leading_zeros64(x: u64) -> u32 {
    x.leading_zeros()
}

#[inline(never)]
pub fn trailing_zeros64(x: i64) -> u32 {
    x.trailing_zeros()
}

#[inline(never)]
pub fn count_ones64(x: u64) -> u32 {
    x.count_ones()
}

#[inline(never)]
pub fn reverse_bits64(x: i64) -> i64 {
    x.reverse_bits()
}

#[inline(never)]
pub fn fold(mut x: u64, mut n: u32) -> u64 {
    while n != 0 {
        x = x
            .rotate_left(x.trailing_zeros())
            .wrapping_add(x.swap_bytes())
            ^ x.reverse_bits();
        n -= 1;
    }
    x
}
