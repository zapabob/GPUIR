#![no_std]
macro_rules! wide {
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
            pub fn chain(x: $t, y: $t, z: $t) -> $t {
                x.saturating_add(y).saturating_sub(z).saturating_mul(y)
            }
            #[inline(never)]
            pub fn plus(x: $t, y: $t) -> $t {
                x + y
            }
            #[inline(never)]
            pub fn minus(x: $t, y: $t) -> $t {
                x - y
            }
            #[inline(never)]
            pub fn product(x: $t, y: $t) -> $t {
                x * y
            }
            #[inline(never)]
            pub fn overflow(x: $t, y: $t) -> bool {
                x.overflowing_mul(y).1
            }
        }
    };
}
wide!(signed, i128);
wide!(unsigned, u128);
#[inline(never)]
pub fn neg(x: i128) -> i128 {
    -x
}
