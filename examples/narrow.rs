#![no_std]
macro_rules! narrow {
    ($module:ident,$t:ty) => {
        pub mod $module {
            #[inline(never)]
            pub fn add(a: $t, b: $t) -> $t {
                a + b
            }
            #[inline(never)]
            pub fn sub(a: $t, b: $t) -> $t {
                a - b
            }
            #[inline(never)]
            pub fn mul(a: $t, b: $t) -> $t {
                a * b
            }
            #[inline(never)]
            pub fn div(a: $t, b: $t) -> $t {
                a / b
            }
            #[inline(never)]
            pub fn rem(a: $t, b: $t) -> $t {
                a % b
            }
            #[inline(never)]
            pub fn left(a: $t, b: u32) -> $t {
                a << b
            }
            #[inline(never)]
            pub fn right(a: $t, b: u32) -> $t {
                a >> b
            }
            #[inline(never)]
            pub fn wrap_add(a: $t, b: $t) -> $t {
                a.wrapping_add(b)
            }
            #[inline(never)]
            pub fn wrap_sub(a: $t, b: $t) -> $t {
                a.wrapping_sub(b)
            }
            #[inline(never)]
            pub fn wrap_mul(a: $t, b: $t) -> $t {
                a.wrapping_mul(b)
            }
            #[inline(never)]
            pub fn wrap_left(a: $t, b: u32) -> $t {
                a.wrapping_shl(b)
            }
            #[inline(never)]
            pub fn wrap_right(a: $t, b: u32) -> $t {
                a.wrapping_shr(b)
            }
            #[inline(never)]
            pub fn bits(a: $t, b: $t) -> $t {
                (!a & b) ^ (a | !b)
            }
            #[inline(never)]
            pub fn less(a: $t, b: $t) -> bool {
                a < b
            }
            #[inline(never)]
            pub fn add_flag(a: $t, b: $t) -> bool {
                a.overflowing_add(b).1
            }
            #[inline(never)]
            pub fn sub_flag(a: $t, b: $t) -> bool {
                a.overflowing_sub(b).1
            }
            #[inline(never)]
            pub fn mul_flag(a: $t, b: $t) -> bool {
                a.overflowing_mul(b).1
            }
        }
    };
}
narrow!(byte, u8);
narrow!(word, u16);
narrow!(signed_byte, i8);
narrow!(signed_word, i16);
#[inline(never)]
pub fn neg8(x: i8) -> i8 {
    -x
}
#[inline(never)]
pub fn neg16(x: i16) -> i16 {
    -x
}
