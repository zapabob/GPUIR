#![no_std]
// Each move needs a dispatch label per arm plus a join. The scalar ISA
// permits 32 labels in total, including the original MIR blocks.
#[repr(u32)]
pub enum Many {
    A0(u64, u64),
    A1,
    A2,
    A3,
    A4,
    A5,
    A6,
    A7,
    A8,
    A9,
    A10,
    A11,
    A12,
    A13,
    A14,
    A15,
    A16,
    A17,
    A18,
    A19,
    A20,
    A21,
    A22,
    A23,
    A24,
    A25,
    A26,
    A27,
    A28,
    A29,
    A30,
    A31,
}
#[inline(never)]
pub fn move_many(input: Many) -> Many {
    input
}
