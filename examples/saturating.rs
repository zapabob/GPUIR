#![no_std]

macro_rules! saturating {
    ($name:ident,$t:ty) => {
        pub mod $name {
            #[inline(never)]
            pub fn add(x: $t, y: $t) -> $t {
                x.saturating_add(y)
            }
            #[inline(never)]
            pub fn sub(x: $t, y: $t) -> $t {
                x.saturating_sub(y)
            }
            #[inline(never)]
            pub fn mul(x: $t, y: $t) -> $t {
                x.saturating_mul(y)
            }
            #[inline(never)]
            pub fn chain(x: $t, y: $t) -> $t {
                let sum = x.saturating_add(y);
                let difference = x.saturating_sub(y);
                sum.saturating_sub(difference).saturating_add(x)
            }
        }
    };
}
saturating!(byte, u8);
saturating!(signed_byte, i8);
saturating!(word, u16);
saturating!(signed_word, i16);
saturating!(dword, u32);
saturating!(signed_dword, i32);
saturating!(qword, u64);
saturating!(signed_qword, i64);
saturating!(size, usize);
saturating!(signed_size, isize);
