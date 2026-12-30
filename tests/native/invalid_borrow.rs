//! rustc must reject this before calling GPU codegen.
pub fn bad(value: &mut u32) -> u32 {
    let first = &mut *value;
    let second = &mut *value;
    *first += 1;
    *second
}
