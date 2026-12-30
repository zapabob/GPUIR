#![no_std]
#[repr(transparent)]
pub struct ParseCode(pub i32);
#[repr(transparent)]
pub struct AppCode(pub i64);
impl core::ops::Add<ParseCode> for AppCode {
    type Output = Self;
    #[inline(never)]
    fn add(self, rhs: ParseCode) -> Self {
        Self(self.0.wrapping_add(i64::from(rhs.0)))
    }
}
#[inline(never)]
pub fn add_code(a: AppCode, b: ParseCode) -> AppCode {
    a + b
}
impl From<ParseCode> for AppCode {
    #[inline(never)]
    fn from(code: ParseCode) -> Self {
        Self((code.0 as i64).wrapping_mul(17).wrapping_sub(31))
    }
}
#[inline(never)]
pub fn convert(x: Result<u32, ParseCode>, y: Result<u32, ParseCode>) -> Result<u64, AppCode> {
    Ok(u64::from(x?).wrapping_add(u64::from(y?)))
}
#[inline(never)]
pub fn convert_mixed(x: Result<u64, ParseCode>) -> Result<u64, AppCode> {
    Ok(x?)
}
#[inline(never)]
pub fn map_code(x: Result<u32, ParseCode>) -> Result<u32, AppCode> {
    Ok(x?)
}

#[repr(transparent)]
pub struct Code<T>(pub T);

impl From<u32> for Code<u64> {
    #[inline(always)]
    fn from(n: u32) -> Self {
        Self(u64::from(n) ^ 0x8000_0000_0000_0000)
    }
}
#[inline(never)]
pub fn inline_code(x: Result<u32, u32>) -> Result<u64, Code<u64>> {
    Ok(u64::from(x?))
}

impl AppCode {
    #[inline(never)]
    pub fn adjust(self, bias: i64) -> Self {
        Self(self.0.wrapping_add(bias))
    }
}
#[inline(never)]
pub fn chained(code: ParseCode, bias: i64) -> AppCode {
    AppCode::from(code).adjust(bias)
}

pub trait Decode {
    fn decode(self, salt: i64) -> i64;
}
impl Decode for ParseCode {
    #[inline(never)]
    fn decode(self, salt: i64) -> i64 {
        (self.0 as i64) ^ salt
    }
}
impl Decode for AppCode {
    #[inline(never)]
    fn decode(self, salt: i64) -> i64 {
        self.0.wrapping_sub(salt)
    }
}
#[inline(never)]
pub fn decode<T: Decode>(code: T, salt: i64) -> i64 {
    code.decode(salt)
}
#[inline(never)]
pub fn both_codes(x: ParseCode, y: AppCode, salt: i64) -> i64 {
    decode(x, salt).wrapping_add(decode(y, salt))
}
#[repr(transparent)]
pub struct Ratio(pub i64);
impl From<ParseCode> for Ratio {
    #[inline(never)]
    fn from(code: ParseCode) -> Self {
        Self(100_000 / i64::from(code.0))
    }
}
#[inline(never)]
pub fn checked_conversion(x: Result<u32, ParseCode>) -> Result<u64, Ratio> {
    Ok(u64::from(x?))
}
