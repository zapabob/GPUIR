#![no_std]
extern crate alloc;
use alloc::{string::String, sync::Arc, vec::Vec};
#[repr(align(256))]
pub struct Aligned(pub u32);
#[inline(never)]
pub fn empty_aligned() -> Vec<Aligned> {
    Vec::new()
}
#[inline(never)]
pub fn empty_units() -> Vec<()> {
    Vec::new()
}
#[inline(never)]
pub fn empty_text() -> String {
    String::new()
}
#[inline(never)]
pub fn take_text(s: &mut String) -> String {
    core::mem::take(s)
}
#[inline(never)]
pub fn take_vec(v: &mut Vec<u64>) -> Vec<u64> {
    core::mem::take(v)
}
#[inline(never)]
pub fn exchange(v: &mut Vec<u64>, new: Vec<u64>) -> Vec<u64> {
    core::mem::replace(v, new)
}
#[inline(never)]
pub fn replace_text(v: &mut String, new: String) -> String {
    core::mem::replace(v, new)
}
#[inline(never)]
pub fn text_len(s: &String) -> usize {
    s.len()
}
#[inline(never)]
pub fn count(v: &Vec<u64>) -> usize {
    v.len()
}
#[inline(never)]
pub fn outcome(v: Vec<u64>) -> Result<Vec<u64>, String> {
    Ok(v)
}
#[inline(never)]
pub fn failure(s: String) -> Result<Vec<u64>, String> {
    Err(s)
}
#[inline(never)]
pub fn forward(v: Result<Vec<u64>, String>) -> Result<Vec<u64>, String> {
    v
}
#[inline(never)]
pub fn relay(s: String) -> String {
    s
}
#[inline(never)]
pub fn buffer(v: Vec<u64>) -> Vec<u64> {
    v
}
#[inline(never)]
pub fn order(a: String, b: String, reverse: bool) -> (String, String) {
    if reverse {
        (b, a)
    } else {
        (a, b)
    }
}
#[inline(never)]
pub fn unpack(p: (String, Vec<u8>)) -> (Vec<u8>, String) {
    (p.1, p.0)
}
#[inline(never)]
pub fn some(a: String) -> Option<String> {
    Some(a)
}
#[inline(never)]
pub fn wrap(v: Vec<u8>) -> Option<Vec<u8>> {
    Some(v)
}
#[inline(never)]
pub fn into_bytes(s: String) -> Vec<u8> {
    s.into_bytes()
}
#[inline(never)]
pub fn with_len(s: String) -> (String, usize) {
    let len = s.len();
    (s, len)
}
#[inline(never)]
pub fn optional(s: Option<String>) -> Option<String> {
    s
}
#[inline(never)]
pub fn tracked(v: Vec<Arc<u32>>) -> Vec<Arc<u32>> {
    v
}
#[inline(never)]
pub fn units(v: Vec<()>) -> Vec<()> {
    v
}
#[inline(never)]
pub fn nested(v: Vec<String>) -> Vec<String> {
    v
}
