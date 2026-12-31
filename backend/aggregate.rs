//! Scalarise aggregate MIR using rustc's physical field offsets. Source order
//! selects the field, whereas the ABI chooses its home in memory or registers.
use crate::scalar::{flags, memory_width, MAX_LABELS, MAX_OPS};
use rustc_middle::{
    mir::*,
    ty::{
        self,
        layout::{LayoutCx, TyAndLayout},
        TyCtxt,
    },
};
use rustc_target::callconv::PassMode;

type Value = (u32, u64);
const ZERO: Value = (255, 0);
fn byte_slice(t: ty::Ty<'_>) -> bool {
    matches!(t.kind(),ty::Ref(_,inner,_) if matches!(inner.kind(),ty::Slice(elem) if matches!(elem.kind(),ty::Uint(ty::UintTy::U8))))
}
fn slice_ty(t: ty::Ty<'_>) -> bool {
    matches!(t.kind(),ty::Ref(_,inner,_) if matches!(inner.kind(),ty::Str|ty::Slice(_)))
}
pub(crate) fn slice_abi(t: ty::Ty<'_>) -> bool {
    slice_ty(t) || matches!(t.kind(),ty::Adt(_,args) if args.types().any(slice_ty))
}
pub(crate) fn buffer_ref<'t>(tcx: TyCtxt<'t>, t: ty::Ty<'t>) -> Option<ty::Ty<'t>> {
    let ty::Ref(_, inner, _) = t.kind() else {
        return None;
    };
    let ty::Adt(def, _) = inner.kind() else {
        return None;
    };
    let vector = |t: ty::Ty<'t>| matches!(t.kind(),ty::Adt(d,_) if tcx.is_diagnostic_item(rustc_span::sym::Vec,d.did()));
    // String and single-field vector wrappers share this projection path.
    if vector(inner) {
        return Some(inner);
    }
    if !def.is_struct() || def.non_enum_variant().fields.len() != 1 {
        return None;
    }
    let env = ty::TypingEnv::fully_monomorphized();
    let layout = tcx.layout_of(env.as_query_input(inner)).ok()?;
    vector(layout.field(&LayoutCx::new(tcx, env), 0).ty).then_some(inner)
}
// Empty RawVec uses an aligned, provenance-free dangling address. Preserve
// rustc's physical order and reject relocations, padding and overlapping words.
fn buffer_words<'t>(
    tcx: TyCtxt<'t>,
    val: ConstValue,
    t: ty::Ty<'t>,
    at: u64,
    words: &mut [Option<u64>; 2],
) -> Option<()> {
    let env = ty::TypingEnv::fully_monomorphized();
    let layout = tcx.layout_of(env.as_query_input(t)).ok()?;
    let size = layout.size.bytes();
    if size == 0 {
        return Some(());
    }
    if at.checked_add(size)? > 16 {
        return None;
    }
    if let Some(bits) = val.try_to_scalar_int() {
        if size != 8 || at % 8 != 0 {
            return None;
        }
        let slot = words.get_mut((at / 8) as usize)?;
        if slot
            .replace(bits.to_bits_unchecked().try_into().ok()?)
            .is_some()
        {
            return None;
        }
        return Some(());
    }
    if !matches!(t.kind(), ty::Adt(def, _) if def.is_struct()) {
        return None;
    }
    let parts = tcx.try_destructure_mir_constant_for_user_output(val, t)?;
    if parts.fields.len() != layout.fields.count() {
        return None;
    }
    for (i, &(field, ty)) in parts.fields.iter().enumerate() {
        buffer_words(
            tcx,
            field,
            ty,
            at.checked_add(layout.fields.offset(i).bytes())?,
            words,
        )?;
    }
    Some(())
}
#[derive(Clone)]
enum Literal {
    Bits(u64),
    Text(Vec<u8>),
}
impl Literal {
    fn text(tcx: TyCtxt<'_>, val: ConstValue) -> Option<Self> {
        let bytes = val.try_get_slice_bytes_for_diagnostics(tcx)?;
        if bytes.len() > 512 {
            return None;
        }
        std::str::from_utf8(bytes).ok()?;
        Some(Self::Text(bytes.to_vec()))
    }
    fn read<'t>(tcx: TyCtxt<'t>, op: &Operand<'t>) -> Option<Self> {
        let Operand::Constant(c) = op else {
            return None;
        };
        if matches!(c.const_.ty().kind(),ty::Ref(_,t,_) if t.is_str()) {
            let val = c
                .const_
                .eval(tcx, ty::TypingEnv::fully_monomorphized(), c.span)
                .ok()?;
            return Self::text(tcx, val);
        }
        Some(Self::Bits(value(&[], op)?.1))
    }
    fn write(&self, dst: &Node, out: &mut Stream) -> Option<()> {
        match self {
            Self::Bits(bits) if dst.width != 0 => out.mov(dst, (255, *bits)),
            Self::Text(bytes) if dst.text => {
                let [ptr, len] = dst.fields.as_slice() else {
                    return None;
                };
                out.emit(51, ptr.slot, (255, bytes.len() as u64), ZERO);
                for part in bytes.chunks(8) {
                    let mut word = [0; 8];
                    word[..part.len()].copy_from_slice(part);
                    out.emit(
                        29,
                        0,
                        (255, u64::from_le_bytes(word)),
                        (255, part.len() as u64),
                    );
                }
                out.mov(len, (255, bytes.len() as u64));
            }
            _ => return None,
        }
        Some(())
    }
}

// A tuple constructed entirely from constants needs no virtual registers.
// Only fold temporaries with one whole-place definition and no field writes.
fn constant_tuples<'t>(tcx: TyCtxt<'t>, body: &Body<'t>) -> Vec<Option<Vec<Literal>>> {
    let mut tuples: Vec<Option<Vec<Literal>>> = vec![None; body.local_decls.len()];
    let mut written = vec![false; tuples.len()];
    for bb in body.basic_blocks.iter() {
        for stmt in &bb.statements {
            let StatementKind::Assign(a) = &stmt.kind else {
                continue;
            };
            let i = a.0.local.index();
            if i <= body.arg_count {
                continue;
            }
            let repeated = std::mem::replace(&mut written[i], true);
            if repeated || !a.0.projection.is_empty() {
                tuples[i] = None;
                continue;
            }
            if let Rvalue::Aggregate(k, fields) = &a.1 {
                if matches!(**k, AggregateKind::Tuple) {
                    tuples[i] = fields.iter().map(|op| Literal::read(tcx, op)).collect();
                    // Leave ordinary numeric tuples on the existing projection path.
                    if tuples[i]
                        .as_ref()
                        .is_some_and(|v| !v.iter().any(|f| matches!(f, Literal::Text(_))))
                    {
                        tuples[i] = None;
                    }
                }
            }
        }
    }
    tuples
}
#[derive(Clone, Default)]
struct Node {
    borrowed: bool,
    // Physical words of a buffer descriptor are transferable as a unit only.
    opaque: bool,
    slice: bool,
    text: bool,
    constants: Option<Vec<Literal>>,
    tag: Option<Box<Node>>,
    // An enum such as Result<!, E> carries no physical discriminant.
    single: Option<usize>,
    // A single invalid scalar value encodes the otherwise empty variant.
    niche: Option<(usize, u64)>,
    discriminant: u64,
    offset: u32,
    width: u32,
    mode: u32,
    slot: u32,
    fields: Vec<Node>,
}
impl Node {
    fn layout<'t>(
        cx: &LayoutCx<'t>,
        l: TyAndLayout<'t>,
        offset: u64,
        budget: &mut usize,
    ) -> Option<Self> {
        *budget = budget.checked_sub(1)?;
        if offset > 0x7fffff || l.size.bytes() == 0 {
            return None;
        }
        let mut n = Self {
            offset: offset as u32,
            width: 0,
            mode: 0,
            slot: 0,
            ..Self::default()
        };
        if let Some(m) = flags(l.ty) {
            n.width = if l.ty.is_bool() {
                48
            } else {
                memory_width(l.ty)?
            };
            n.mode = m;
            return Some(n);
        }
        match l.ty.kind() {
            ty::Adt(def, args)
                if cx
                    .calc
                    .cx
                    .is_diagnostic_item(rustc_span::sym::Vec, def.did()) =>
            {
                // A move transfers ownership of the allocation. Never follow
                // its pointer or assume a particular pointer/capacity order.
                if l.fields.count() != 2 || l.size.bytes() != 24 || args.types().count() != 2 {
                    return None;
                }
                let allocator = cx
                    .calc
                    .cx
                    .layout_of(ty::TypingEnv::fully_monomorphized().as_query_input(args.type_at(1)))
                    .ok()?;
                if allocator.size.bytes() != 0 {
                    return None;
                }
                *budget = budget.checked_sub(4)?;
                for i in 0..2 {
                    let field = l.field(cx, i);
                    let at = l.fields.offset(i).bytes();
                    if at.checked_add(field.size.bytes())? > 24
                        || offset + at + field.size.bytes() > 0x800000
                    {
                        return None;
                    }
                    let word = |pos: u64| Self {
                        offset: pos as u32,
                        width: 32,
                        mode: 256,
                        ..Self::default()
                    };
                    let pos = offset + at;
                    if field.ty == cx.calc.cx.types.usize {
                        n.fields.push(word(pos));
                    } else if field.size.bytes() == 16 {
                        n.fields.push(Self {
                            opaque: true,
                            offset: pos as u32,
                            fields: vec![word(pos), word(pos + 8)],
                            ..Self::default()
                        });
                    } else {
                        return None;
                    }
                }
                let [a, b] = n.fields.as_slice() else {
                    return None;
                };
                let (buf, len) = if a.opaque { (a, b) } else { (b, a) };
                if !buf.opaque
                    || len.width != 32
                    || !matches!(
                        (buf.offset - n.offset, len.offset - n.offset),
                        (0, 16) | (8, 0)
                    )
                {
                    return None;
                }
                return Some(n);
            }
            ty::Ref(_, t, _) if slice_ty(l.ty) && l.size.bytes() == 16 && l.fields.count() == 2 => {
                *budget = budget.checked_sub(2)?;
                n.text = t.is_str();
                n.slice = true;
                for i in 0..2 {
                    let pos = offset + l.fields.offset(i).bytes();
                    if pos > 0x7fffff {
                        return None;
                    }
                    n.fields.push(Self {
                        offset: pos as u32,
                        width: 32,
                        mode: 256,
                        ..Self::default()
                    });
                }
                return Some(n);
            }
            ty::Adt(def, _) if def.is_enum() && def.destructor(cx.calc.cx).is_none() => {
                use rustc_abi::{Primitive, TagEncoding, Variants};
                if let Variants::Single { index } = &l.variants {
                    let count = def.variants().len();
                    *budget = budget.checked_sub(count)?;
                    n.single = Some(index.index());
                    n.fields.resize_with(count, Self::default);
                    let arm = n.fields.get_mut(index.index())?;
                    arm.discriminant = def
                        .discriminant_for_variant(cx.calc.cx, *index)
                        .val
                        .try_into()
                        .ok()?;
                    let variant = l.for_variant(cx, *index);
                    arm.fields = Self::layout_fields(cx, variant, offset, l.size.bytes(), budget)?;
                    return Some(n);
                }
                let Variants::Multiple {
                    tag,
                    tag_field,
                    tag_encoding,
                    variants,
                } = &l.variants
                else {
                    return None;
                };
                let null_niche = matches!(tag.primitive(), Primitive::Pointer(_))
                    && matches!(tag_encoding, TagEncoding::Niche { niche_start: 0, .. });
                if !(null_niche
                    || matches!(
                        tag.primitive(),
                        Primitive::Int(_, rustc_abi::Signedness::Unsigned)
                    ))
                    || variants.len() > *budget
                {
                    return None;
                }
                if let TagEncoding::Niche {
                    untagged_variant,
                    niche_variants,
                    niche_start,
                } = tag_encoding
                {
                    if variants.len() != 2
                        || niche_variants.start != niche_variants.last
                        || niche_variants.start == *untagged_variant
                    {
                        return None;
                    }
                    n.niche = Some((
                        niche_variants.start.index(),
                        (*niche_start).try_into().ok()?,
                    ));
                }
                let width = match tag.size(&cx.calc.cx).bytes() {
                    1 => 48,
                    2 => 64,
                    4 => 16,
                    8 => 32,
                    _ => return None,
                };
                let pos = offset + l.fields.offset(tag_field.index()).bytes();
                if pos > 0x7fffff {
                    return None;
                }
                n.tag = Some(Box::new(Self {
                    width,
                    offset: pos as u32,
                    ..Self::default()
                }));
                for (v, _) in variants.iter_enumerated() {
                    *budget = budget.checked_sub(1)?;
                    let variant = l.for_variant(cx, v);
                    let mut payload = Self {
                        discriminant: def
                            .discriminant_for_variant(cx.calc.cx, v)
                            .val
                            .try_into()
                            .ok()?,
                        ..Self::default()
                    };
                    if n.niche.is_some() && payload.discriminant != v.index() as u64 {
                        return None;
                    }
                    payload.fields =
                        Self::layout_fields(cx, variant, offset, l.size.bytes(), budget)?;
                    n.fields.push(payload);
                }
                return Some(n);
            }
            ty::Adt(d, _)
                if d.is_struct() && d.destructor(cx.calc.cx).is_none() && !d.repr().packed() => {}
            ty::Tuple(..) | ty::Array(..) => {}
            _ => return None,
        }
        n.fields = Self::layout_fields(cx, l, offset, l.size.bytes(), budget)?;
        (!n.fields.is_empty()).then_some(n)
    }
    fn layout_fields<'t>(
        cx: &LayoutCx<'t>,
        l: TyAndLayout<'t>,
        offset: u64,
        container: u64,
        budget: &mut usize,
    ) -> Option<Vec<Self>> {
        if l.fields.count() > *budget {
            return None;
        }
        let mut fields = Vec::with_capacity(l.fields.count());
        for i in 0..l.fields.count() {
            let child = l.field(cx, i);
            let off = l.fields.offset(i).bytes();
            if off.checked_add(child.size.bytes())? > container {
                return None;
            }
            fields.push(Self::layout(cx, child, offset.checked_add(off)?, budget)?);
        }
        Some(fields)
    }
    fn leaves(&mut self, f: &mut impl FnMut(&mut Self) -> Option<()>) -> Option<()> {
        if let Some(tag) = &mut self.tag {
            f(tag)?;
        }
        if self.fields.is_empty() {
            if self.width == 0 {
                return Some(());
            }
            return f(self);
        }
        for field in &mut self.fields {
            field.leaves(f)?;
        }
        Some(())
    }
    fn write_tag(&self, index: usize, out: &mut Stream) -> Option<()> {
        if let Some(only) = self.single {
            return (index == only).then_some(());
        }
        let tag = self.tag.as_ref()?;
        let bits = if let Some((empty, value)) = self.niche {
            if index != empty {
                return Some(());
            }
            // A returned None has no length. Do not expose an uninitialised
            // register in the second half of the outgoing pair.
            if tag.slot == 0 {
                if let Some((_, len)) = self.niche_pair() {
                    out.mov(len, ZERO);
                }
            }
            value
        } else {
            self.fields.get(index)?.discriminant
        };
        out.mov(tag, (255, bits));
        Some(())
    }
    fn is_enum(&self) -> bool {
        self.tag.is_some() || self.single.is_some()
    }
    fn local_slots(&mut self, fresh: &mut impl FnMut() -> Option<u32>) -> Option<()> {
        if self.width != 0 {
            self.slot = fresh()?;
        }
        for field in &mut self.fields {
            field.local_slots(fresh)?;
        }
        if let Some(tag) = &mut self.tag {
            if let Some((empty, _)) = self.niche {
                // The niche is the payload field itself. Keep that alias when
                // moving from an indirect argument into virtual registers.
                let mut alias = None;
                self.fields
                    .get_mut(1usize.checked_sub(empty)?)?
                    .leaves(&mut |v| {
                        if v.offset == tag.offset
                            && v.width == tag.width
                            && alias.replace(v.slot).is_some()
                        {
                            return None;
                        }
                        Some(())
                    })?;
                tag.slot = alias?;
            } else {
                tag.slot = fresh()?;
            }
        }
        Some(())
    }
    fn niche_pair(&self) -> Option<(&Node, &Node)> {
        let (empty, 0) = self.niche? else { return None };
        let [payload] = self
            .fields
            .get(1usize.checked_sub(empty)?)?
            .fields
            .as_slice()
        else {
            return None;
        };
        let [ptr, len] = payload.fields.as_slice() else {
            return None;
        };
        (payload.slice
            && self.fields.get(empty)?.fields.is_empty()
            && ptr.offset == self.tag.as_ref()?.offset
            && ptr.width == 32
            && len.width == 32
            && ptr.offset + 8 == len.offset)
            .then_some((ptr, len))
    }
    fn pair(&self) -> Option<(&Node, &Node)> {
        if self.niche.is_some() {
            return self.niche_pair();
        }
        let [a, b] = self.fields.as_slice() else {
            return None;
        };
        if [a, b]
            .iter()
            .any(|x| x.width == 0 || x.mode & 0x400 != 0 || x.width > 32)
        {
            return None;
        }
        Some(if a.offset < b.offset { (a, b) } else { (b, a) })
    }
    fn scalar(&self) -> Option<u32> {
        (self.fields.is_empty() && self.constants.is_none()).then_some(self.slot)
    }
    fn transfer(&self, src: &Node, out: &mut Stream) -> Option<()> {
        if let Some(values) = &src.constants {
            if self.fields.len() != values.len() {
                return None;
            }
            for (field, v) in self.fields.iter().zip(values) {
                v.write(field, out)?;
            }
            return Some(());
        }
        if self.opaque != src.opaque
            || self.single != src.single
            || self.tag.is_some() != src.tag.is_some()
            || self.fields.len() != src.fields.len()
            || self.width != src.width
        {
            return None;
        }
        if let Some(only) = self.single {
            return self.fields.get(only)?.transfer(src.fields.get(only)?, out);
        }
        if let Some(tag) = &src.tag {
            // Inactive arms can overlap and may contain uninitialised padding.
            // Branch before loading any payload, even for a whole-enum move.
            if self.niche != src.niche {
                return None;
            }
            let end = out.label()?;
            let arms = (0..self.fields.len())
                .map(|_| out.label())
                .collect::<Option<Vec<_>>>()?;
            let branch = 21 | if tag.width == 32 { 256 } else { 0 };
            if let Some((empty, invalid)) = self.niche {
                if !self.fields.get(empty)?.fields.is_empty() {
                    return None;
                }
                out.emit(branch, *arms.get(empty)?, (tag.slot, 0), (255, invalid));
                out.emit(20, *arms.get(1usize.checked_sub(empty)?)?, ZERO, ZERO);
            } else {
                for (&arm, from) in arms.iter().zip(&src.fields) {
                    out.emit(branch, arm, (tag.slot, 0), (255, from.discriminant));
                }
                out.emit(50, 0, ZERO, ZERO);
            }
            for (i, (to, from)) in self.fields.iter().zip(&src.fields).enumerate() {
                out.emit(0, arms[i], ZERO, ZERO);
                self.write_tag(i, out)?;
                to.transfer(from, out)?;
                out.emit(20, end, ZERO, ZERO);
            }
            out.emit(0, end, ZERO, ZERO);
            return Some(());
        }
        if self.fields.is_empty() && self.width != 0 {
            out.mov(self, (src.slot, 0));
        }
        for (to, from) in self.fields.iter().zip(&src.fields) {
            to.transfer(from, out)?;
        }
        Some(())
    }
    fn assign<'t>(
        &self,
        tcx: TyCtxt<'t>,
        op: &Operand<'t>,
        vars: &[Node],
        out: &mut Stream,
    ) -> Option<()> {
        match op {
            Operand::Copy(p) | Operand::Move(p) => self.transfer(place(vars, *p)?, out),
            Operand::Constant(c) if self.opaque => {
                let val = c
                    .const_
                    .eval(tcx, ty::TypingEnv::fully_monomorphized(), c.span)
                    .ok()?;
                let mut words = [None; 2];
                buffer_words(tcx, val, c.const_.ty(), 0, &mut words)?;
                let [first, second] = self.fields.as_slice() else {
                    return None;
                };
                out.mov(first, (255, words[0]?));
                out.mov(second, (255, words[1]?));
                Some(())
            }
            Operand::Constant(c) if self.niche.is_some() => {
                let t = c.const_.ty();
                let val = c
                    .const_
                    .eval(tcx, ty::TypingEnv::fully_monomorphized(), c.span)
                    .ok()?;
                let parts = tcx.try_destructure_mir_constant_for_user_output(val, t)?;
                let arm = parts.variant?.index();
                if self.niche?.0 == arm {
                    if !parts.fields.is_empty() {
                        return None;
                    }
                    return self.write_tag(arm, out);
                }
                let [(field, _)] = parts.fields[..] else {
                    return None;
                };
                let [payload] = self.fields.get(arm)?.fields.as_slice() else {
                    return None;
                };
                if !payload.text {
                    return None;
                }
                Literal::text(tcx, field)?.write(payload, out)
            }
            Operand::Constant(_) => Literal::read(tcx, op)?.write(self, out),
            _ => None,
        }
    }
}
fn place<'a>(vars: &'a [Node], p: Place<'_>) -> Option<&'a Node> {
    let mut n = vars.get(p.local.index())?;
    if n.constants.is_some() && !p.projection.is_empty() {
        return None;
    }
    let projection = if n.borrowed {
        let [ProjectionElem::Deref, rest @ ..] = &p.projection[..] else {
            return None;
        };
        rest
    } else {
        &p.projection[..]
    };
    for &proj in projection {
        if n.opaque {
            return None;
        }
        let index = match proj {
            ProjectionElem::Downcast(_, v)
                if n.is_enum() && n.single.is_none_or(|i| i == v.index()) =>
            {
                v.index()
            }
            ProjectionElem::Field(f, _) if !n.is_enum() => f.index(),
            ProjectionElem::ConstantIndex {
                offset,
                from_end: false,
                ..
            } => offset.try_into().ok()?,
            _ => return None,
        };
        n = n.fields.get(index)?;
    }
    Some(n)
}
fn value(vars: &[Node], op: &Operand<'_>) -> Option<Value> {
    match op {
        Operand::Copy(p) | Operand::Move(p) => Some((place(vars, *p)?.scalar()?, 0)),
        Operand::Constant(c) => Some((
            255,
            c.const_
                .try_to_scalar_int()?
                .to_bits_unchecked()
                .try_into()
                .ok()?,
        )),
        _ => None,
    }
}
struct Stream(Vec<u32>);
impl Stream {
    fn runtime(&mut self, kind: u64, dst: u32, args: &[Value]) {
        for (i, &arg) in args.iter().enumerate() {
            self.emit(39, 0, arg, (255, i as u64));
        }
        self.emit(52, dst, ZERO, (255, (kind << 32) | args.len() as u64));
    }
    fn label(&mut self) -> Option<u32> {
        let next = self.0[3];
        if next as usize >= MAX_LABELS {
            return None;
        }
        self.0[3] += 1;
        Some(next)
    }
    fn emit(&mut self, op: u32, d: u32, (a, x): Value, (b, y): Value) {
        self.0.extend([
            op,
            d,
            a,
            b,
            x as u32,
            (x >> 32) as u32,
            y as u32,
            (y >> 32) as u32,
        ]);
    }
    fn mov(&mut self, d: &Node, v: Value) {
        self.emit(if d.width == 32 { 257 } else { 1 }, d.slot, v, ZERO);
    }
}
// Fuse the exact two-block Global allocation and Vec construction. Only
// discard storage markers; any other observable work requires normal lowering.
pub(crate) fn capacity<'t>(tcx: TyCtxt<'t>, b: &Body<'t>, modes: &[&PassMode]) -> Option<Vec<u32>> {
    if !matches!(
        modes,
        [PassMode::Indirect { .. }] | [PassMode::Indirect { .. }, PassMode::Direct(_)]
    ) || b.basic_blocks.len() != 2
    {
        return None;
    }
    let ty::Adt(def, args) = b.return_ty().kind() else {
        return None;
    };
    if !tcx.is_diagnostic_item(rustc_span::sym::Vec, def.did()) {
        return None;
    }
    let env = ty::TypingEnv::fully_monomorphized();
    let cx = LayoutCx::new(tcx, env);
    let layout = tcx.layout_of(env.as_query_input(b.return_ty())).ok()?;
    let elem = tcx.layout_of(env.as_query_input(args.type_at(0))).ok()?;
    // A zero-sized custom allocator can still have different semantics.
    let ty::Adt(allocator, _) = args.type_at(1).kind() else {
        return None;
    };
    if allocator.did().krate != def.did().krate
        || ty::print::with_no_trimmed_paths!(tcx.def_path_str(allocator.did()))
            != "alloc::alloc::Global"
    {
        return None;
    }
    let size = elem.size.bytes();
    let align = elem.align.bytes();
    if layout.size.bytes() != 24
        || layout.fields.offset(0).bytes() != 0
        || layout.fields.offset(1).bytes() != 16
    {
        return None;
    }
    let first = &b.basic_blocks[START_BLOCK];
    let TerminatorKind::Call {
        func,
        args: inputs,
        destination,
        target: Some(target),
        unwind: UnwindAction::Continue,
        ..
    } = &first.terminator.kind
    else {
        return None;
    };
    let ty::FnDef(did, _) = func.ty(&b.local_decls, tcx).kind() else {
        return None;
    };
    if did.is_local()
        || did.krate != def.did().krate
        || ty::print::with_no_trimmed_paths!(tcx.def_path_str(did))
            != "alloc::raw_vec::RawVecInner::<A>::with_capacity_in"
        || target.index() != 1
        || inputs.len() != 3
        || !matches!(inputs[1].node, Operand::Constant(_))
        || !matches!(inputs[2].node, Operand::Constant(_))
    {
        return None;
    }
    let inner = tcx
        .layout_of(env.as_query_input(destination.ty(&b.local_decls, tcx).ty))
        .ok()?;
    if inner.size.bytes() != 16
        || inner.fields.count() != 3
        || inner.field(&cx, 2).size.bytes() != 0
        || inner.fields.offset(0).bytes() != 8
        || inner.fields.offset(1).bytes() != 0
    {
        return None;
    }
    let capacity = match &inputs[0].node {
        Operand::Copy(p) | Operand::Move(p)
            if b.arg_count == 1
                && p.as_local()?.index() == 1
                && b.local_decls[p.local].ty == tcx.types.usize =>
        {
            (2, 0)
        }
        Operand::Constant(_) if b.arg_count == 0 => value(&[], &inputs[0].node)?,
        _ => return None,
    };
    let second = &b.basic_blocks[*target];
    if !matches!(second.terminator.kind, TerminatorKind::Return) {
        return None;
    }
    let mut assignments = Vec::new();
    for (i, bb) in [first, second].iter().enumerate() {
        for s in &bb.statements {
            match &s.kind {
                StatementKind::StorageLive(_) | StatementKind::StorageDead(_) => (),
                StatementKind::Assign(a) if i == 1 => assignments.push(&**a),
                _ => return None,
            }
        }
    }
    let [(raw, Rvalue::Aggregate(_, a)), (ret, Rvalue::Aggregate(_, v))] = assignments.as_slice()
    else {
        return None;
    };
    if ret.as_local() != Some(RETURN_PLACE)
        || raw.as_local().is_none()
        || destination.as_local().is_none()
        || a.len() != 2
        || v.len() != 2
        || a.raw[0].place()? != *destination
        || v.raw[0].place()? != *raw
        || value(&[], &v.raw[1])? != ZERO
    {
        return None;
    }
    // Win64 indirect result in slot 1. Keep the byte count live across the allocator call.
    let imm = |x| (255, x);
    if size == 0 {
        // RawVec holds zero physical capacity even though Vec reports usize::MAX.
        let mut out = Stream(vec![6, 0, 1 + b.arg_count as u32, 1, 0]);
        out.emit(0, 0, ZERO, ZERO);
        for (offset, word) in [(0, 0), (8, align), (16, 0)] {
            out.emit(257, 0x80000021 | (offset << 8), imm(word), ZERO);
        }
        out.emit(22, 0, (1, 0), ZERO);
        out.0[1] = ((out.0.len() - 5) / 8) as u32;
        return Some(out.0);
    }
    let mut out = Stream(vec![6, 0, 1 + b.arg_count as u32, 4, 0]);
    out.emit(0, 0, ZERO, ZERO);
    out.emit(257, 5, capacity, ZERO);
    out.emit(257, 6, imm(align), ZERO);
    // The zero-capacity branch keeps the aligned dangling address. Check
    // isize::MAX before multiplying, even for non-power-of-two sizes.
    out.emit(277, 3, (5, 0), ZERO);
    out.emit(273, 7, (5, 0), imm(i64::MAX as u64 / size));
    out.emit(277, 1, (7, 0), ZERO);
    // TryReserveErrorKind encodes capacity overflow with zero alignment.
    out.emit(39, 0, ZERO, ZERO);
    out.emit(39, 0, ZERO, imm(1));
    out.emit(52, 0, ZERO, imm((2 << 32) | 2));
    out.emit(0, 1, ZERO, ZERO);
    out.emit(260, 8, (5, 0), imm(size));
    // The no-alloc shim must precede __rust_alloc(size, align).
    out.emit(52, 0, ZERO, ZERO);
    out.emit(39, 0, (8, 0), ZERO);
    out.emit(39, 0, imm(align), imm(1));
    out.emit(52, 6, ZERO, imm((1 << 32) | 2));
    out.emit(277, 2, (6, 0), ZERO);
    out.emit(20, 3, ZERO, ZERO);
    out.emit(0, 2, ZERO, ZERO);
    // A null return carries the requested layout into handle_error.
    out.emit(39, 0, imm(align), ZERO);
    out.emit(39, 0, (8, 0), imm(1));
    out.emit(52, 0, ZERO, imm((2 << 32) | 2));
    out.emit(0, 3, ZERO, ZERO);
    for (offset, src) in [(0, (5, 0)), (8, (6, 0)), (16, ZERO)] {
        out.emit(257, 0x80000021 | (offset << 8), src, ZERO);
    }
    out.emit(22, 0, (1, 0), ZERO);
    out.0[1] = ((out.0.len() - 5) / 8) as u32;
    Some(out.0)
}
// The only supported destructor tree consists of Global buffers and
// trivially droppable leaves. None of these calls can unwind.
fn release<'t>(
    tcx: TyCtxt<'t>,
    targets: &[String],
    mut t: ty::Ty<'t>,
    mut node: &Node,
    out: &mut Stream,
    fresh: &mut impl FnMut() -> Option<u32>,
    target: u32,
) -> Option<()> {
    let env = ty::TypingEnv::fully_monomorphized();
    let cx = LayoutCx::new(tcx, env);
    let ty::Adt(owner, _) = t.kind() else {
        return None;
    };
    if !owner.did().is_local()
        && ty::print::with_no_trimmed_paths!(tcx.def_path_str(owner.did()))
            == "alloc::string::String"
    {
        t = tcx.layout_of(env.as_query_input(t)).ok()?.field(&cx, 0).ty;
        node = node.fields.first()?;
    }
    let ty::Adt(def, args) = t.kind() else {
        return None;
    };
    if !tcx.is_diagnostic_item(rustc_span::sym::Vec, def.did()) {
        return None;
    }
    let ty::Adt(alloc, _) = args.type_at(1).kind() else {
        return None;
    };
    let elem = args.type_at(0);
    if alloc.did().krate != def.did().krate
        || ty::print::with_no_trimmed_paths!(tcx.def_path_str(alloc.did()))
            != "alloc::alloc::Global"
    {
        return None;
    }
    let item = tcx.layout_of(env.as_query_input(elem)).ok()?;
    let buf = node.fields.first()?;
    let [cap, ptr] = buf.fields.as_slice() else {
        return None;
    };
    let inner = tcx
        .layout_of(env.as_query_input(t))
        .ok()?
        .field(&cx, 0)
        .field(&cx, 0);
    if !buf.opaque
        || inner.size.bytes() != 16
        || inner.fields.count() != 3
        || inner.fields.offset(0).bytes() != 8
        || inner.fields.offset(1).bytes() != 0
    {
        return None;
    }
    if elem.needs_drop(tcx, env) {
        // Inspect only the initialised prefix. Keep the outer allocation
        // alive while the inner descriptors are loaded in element order.
        let cursor = fresh()?;
        let left = fresh()?;
        let head = out.label()?;
        let next = out.label()?;
        let done = out.label()?;
        out.emit(257, cursor, (ptr.slot, 0), ZERO);
        out.emit(257, left, (node.fields.get(1)?.slot, 0), ZERO);
        out.emit(0, head, ZERO, ZERO);
        out.emit(277, done, (left, 0), ZERO);
        if let Some((method, _)) = crate::cleanup::element(tcx, elem) {
            // Drop takes &mut Self. The receiver is the element's address,
            // not its reference field. The unit rejects unwinding methods.
            let symbol = tcx.symbol_name(method).name;
            let index = targets
                .binary_search_by(|name| name.as_str().cmp(symbol))
                .ok()?;
            out.emit(39, 0, (cursor, 0), ZERO);
            out.emit(40, fresh()?, ZERO, (255, ((index as u64) << 32) | 1));
        } else {
            let ty::Adt(child, _) = elem.kind() else {
                return None;
            };
            if child.did().krate != def.did().krate || item.size.bytes() != 24 {
                return None;
            }
            let mut entry = Node::layout(&cx, item, 0, &mut 256)?;
            entry.leaves(&mut |word| {
                if word.width != 32 || word.offset > 16 {
                    return None;
                }
                word.slot = fresh()?;
                out.emit(47, word.slot, (cursor, 0), (255, word.offset.into()));
                Some(())
            })?;
            release(tcx, targets, elem, &entry, out, fresh, next)?;
        }
        out.emit(0, next, ZERO, ZERO);
        out.emit(258, cursor, (cursor, 0), (255, item.size.bytes()));
        out.emit(259, left, (left, 0), (255, 1));
        out.emit(20, head, ZERO, ZERO);
        out.emit(0, done, ZERO, ZERO);
    }
    if item.size.bytes() != 0 {
        let bytes = fresh()?;
        out.emit(277, target, (cap.slot, 0), ZERO);
        out.emit(260, bytes, (cap.slot, 0), (255, item.size.bytes()));
        out.emit(39, 0, (ptr.slot, 0), ZERO);
        out.emit(39, 0, (bytes, 0), (255, 1));
        out.emit(39, 0, (255, item.align.bytes()), (255, 2));
        // The result slot may already contain a scalar chosen before Drop.
        out.emit(52, bytes, ZERO, (255, (3 << 32) | 3));
    }
    out.emit(20, target, ZERO, ZERO);
    Some(())
}
struct Append {
    // Only initialised scalar fields are read. Padding may be uninitialised.
    fields: Vec<(u64, u32, Value)>,
    result: u32,
}
impl Append {
    fn collect(&mut self, node: &Node, base: u32, size: u64) -> Option<()> {
        if node.is_enum() || node.constants.is_some() || node.opaque || node.borrowed {
            return None;
        }
        if node.fields.is_empty() {
            let offset = u64::from(node.offset.checked_sub(base)?);
            let width = match node.width {
                16 => 4,
                32 => 8,
                48 => 1,
                64 => 2,
                _ => return None,
            };
            if offset + u64::from(width) > size {
                return None;
            }
            self.fields.push((offset, width, (node.slot, 0)));
        } else {
            for field in &node.fields {
                self.collect(field, base, size)?;
            }
        }
        Some(())
    }
    fn read(vars: &[Node], input: &Operand<'_>, size: u64, result: u32) -> Option<Self> {
        let mut append = Self {
            fields: Vec::new(),
            result,
        };
        if size == 0 {
            return Some(append);
        }
        if let Some(p) = input.place() {
            let node = place(vars, p)?;
            append.collect(node, node.offset, size)?;
        } else if matches!(size, 1 | 2 | 4 | 8) {
            append.fields.push((0, size as u32, value(vars, input)?));
        }
        (!append.fields.is_empty()).then_some(append)
    }
}
fn push_layout<'t>(
    tcx: TyCtxt<'t>,
    func: ty::Ty<'t>,
    receiver: ty::Ty<'t>,
    input: ty::Ty<'t>,
) -> Option<(u64, u64)> {
    let ty::FnDef(did, _) = func.kind() else {
        return None;
    };
    if did.is_local()
        || ty::print::with_no_trimmed_paths!(tcx.def_path_str(did))
            != "alloc::vec::Vec::<T, A>::push_mut"
    {
        return None;
    }
    let ty::Ref(_, vec, m) = receiver.kind() else {
        return None;
    };
    let ty::Adt(def, params) = vec.kind() else {
        return None;
    };
    let ty::Adt(allocator, _) = params.type_at(1).kind() else {
        return None;
    };
    let elem = params.type_at(0);
    if !m.is_mut()
        || def.did().krate != did.krate
        || !tcx.is_diagnostic_item(rustc_span::sym::Vec, def.did())
        || allocator.did().krate != did.krate
        || ty::print::with_no_trimmed_paths!(tcx.def_path_str(allocator.did()))
            != "alloc::alloc::Global"
        || elem != input
    {
        return None;
    }
    let env = ty::TypingEnv::fully_monomorphized();
    let cx = LayoutCx::new(tcx, env);
    let layout = tcx.layout_of(env.as_query_input(vec)).ok()?;
    let inner = layout.field(&cx, 0).field(&cx, 0);
    let item = tcx.layout_of(env.as_query_input(elem)).ok()?;
    let size = item.size.bytes();
    if layout.size.bytes() != 24
        || layout.fields.offset(0).bytes() != 0
        || layout.fields.offset(1).bytes() != 16
        || inner.size.bytes() != 16
        || inner.fields.offset(0).bytes() != 8
        || inner.fields.offset(1).bytes() != 0
    {
        return None;
    }
    Some((size, item.align.bytes()))
}

// Rust may export a monomorphised RawVec helper from the rlib. Its
// receiver has only two words and no Vec length field.
pub fn grow_one<'t>(tcx: TyCtxt<'t>, instance: ty::Instance<'t>) -> Option<Vec<u32>> {
    let env = ty::TypingEnv::fully_monomorphized();
    let abi = tcx
        .fn_abi_of_instance(env.as_query_input((instance, ty::List::empty())))
        .ok()?;
    let [arg] = abi.args.as_ref() else {
        return None;
    };
    let ty::Ref(_, raw, m) = arg.layout.ty.kind() else {
        return None;
    };
    let ty::Adt(def, args) = raw.kind() else {
        return None;
    };
    let ty::Adt(alloc, _) = args.type_at(1).kind() else {
        return None;
    };
    let cx = LayoutCx::new(tcx, env);
    let l = tcx.layout_of(env.as_query_input(raw)).ok()?;
    let inner = l.field(&cx, 0);
    let item = tcx.layout_of(env.as_query_input(args.type_at(0))).ok()?;
    if !m.is_mut()
        || !matches!(abi.ret.mode, PassMode::Ignore)
        || alloc.did().krate != def.did().krate
        || ty::print::with_no_trimmed_paths!(tcx.def_path_str(alloc.did()))
            != "alloc::alloc::Global"
        || l.size.bytes() != 16
        || inner.fields.offset(0).bytes() != 8
        || inner.fields.offset(1).bytes() != 0
    {
        return None;
    }
    let mut s = Stream(vec![6, 0, 1, 1, 0]);
    s.emit(0, 0, ZERO, ZERO);
    s.grow(
        item.size.bytes(),
        item.align.bytes(),
        1,
        None,
        [5, 6, 7, 8, 9, 10],
    )?;
    s.emit(22, 0, ZERO, ZERO);
    s.0[1] = ((s.0.len() - 5) / 8) as u32;
    Some(s.0)
}

impl Stream {
    // Each call site gets private labels. Reuse scratch slots across sites,
    // since no scratch value is live when the next MIR block starts.
    fn grow(
        &mut self,
        size: u64,
        align: u64,
        home: u32,
        append: Option<Append>,
        scratch: [u32; 6],
    ) -> Option<()> {
        let s = self;
        let imm = |x| (255, x);
        let [cap, ptr, len, new_cap, bytes, tmp] = scratch.map(|r| (r, 0));
        if size == 0 {
            // A zero-sized RawVec cannot grow. A push may still advance the
            // logical length without touching either the buffer or allocator.
            if let Some(append) = append {
                let full = s.label()?;
                let done = s.label()?;
                s.emit(47, len.0, (home, 0), imm(16));
                s.emit(277, full, len, imm(u64::MAX));
                s.emit(47, append.result, (home, 0), imm(8));
                s.emit(258, 0x80001020 | home, len, imm(1));
                s.emit(20, done, ZERO, ZERO);
                s.emit(0, full, ZERO, ZERO);
                s.runtime(2, tmp.0, &[ZERO, ZERO]);
                s.emit(0, done, ZERO, ZERO);
            } else {
                s.runtime(2, tmp.0, &[ZERO, ZERO]);
            }
            return Some(());
        }
        let [grow, clamped, valid, allocate, check, write, success] = [
            s.label()?,
            s.label()?,
            s.label()?,
            s.label()?,
            s.label()?,
            s.label()?,
            s.label()?,
        ];
        let minimum = match size {
            1 => 8,
            2..=1024 => 4,
            _ => 1,
        };

        for (dst, offset) in [(cap, 0), (ptr, 8)] {
            s.emit(47, dst.0, (home, 0), imm(offset));
        }
        if append.is_some() {
            s.emit(47, len.0, (home, 0), imm(16));
            s.emit(277, grow, len, cap);
            s.emit(20, write, ZERO, ZERO);
        }
        // A full vector doubles, with a minimum even for a small non-empty allocation.
        s.emit(0, grow, ZERO, ZERO);
        s.emit(258, new_cap.0, cap, cap);
        s.emit(271, tmp.0, new_cap, imm(minimum));
        s.emit(277, clamped, tmp, ZERO);
        s.emit(257, new_cap.0, imm(minimum), ZERO);
        s.emit(0, clamped, ZERO, ZERO);
        s.emit(273, tmp.0, new_cap, imm(i64::MAX as u64 / size));
        s.emit(277, valid, tmp, ZERO);
        s.runtime(2, tmp.0, &[ZERO, ZERO]);
        s.emit(0, valid, ZERO, ZERO);
        s.emit(260, bytes.0, new_cap, imm(size));
        s.emit(277, allocate, cap, ZERO);
        s.emit(260, tmp.0, cap, imm(size));
        s.runtime(4, ptr.0, &[ptr, tmp, imm(align), bytes]);
        s.emit(20, check, ZERO, ZERO);
        s.emit(0, allocate, ZERO, ZERO);
        s.runtime(0, tmp.0, &[]);
        s.runtime(1, ptr.0, &[bytes, imm(align)]);
        s.emit(0, check, ZERO, ZERO);
        // Publish the new descriptor only after a successful allocation.

        s.emit(270, tmp.0, ptr, ZERO);
        s.emit(277, success, tmp, imm(1));
        s.runtime(2, tmp.0, &[imm(align), bytes]);
        s.emit(0, success, ZERO, ZERO);
        s.emit(257, 0x80000020 | home, new_cap, ZERO);
        s.emit(257, 0x80000820 | home, ptr, ZERO);
        s.emit(0, write, ZERO, ZERO);
        if let Some(append) = append {
            s.emit(260, tmp.0, len, imm(size));
            s.emit(258, tmp.0, ptr, tmp);
            for (offset, width, input) in append.fields {
                let address = if offset == 0 {
                    tmp
                } else {
                    s.emit(258, bytes.0, tmp, imm(offset));
                    bytes
                };
                s.emit(53, width, address, input);
            }
            s.emit(257, append.result, tmp, ZERO);
            s.emit(258, 0x80001020 | home, len, imm(1));
        }

        Some(())
    }
}
pub fn lower<'t>(
    tcx: TyCtxt<'t>,
    b: &Body<'t>,
    modes: &[&PassMode],
    targets: &[String],
) -> Option<Vec<u32>> {
    lower_inner(tcx, b, modes, targets, None)
}

// Follow immutable buffer descriptors through moves. At a join, the same
// instruction can need different saved pointers depending on live drop flags.
#[derive(Clone)]
struct GuardCase {
    flags: Vec<Option<u128>>,
    saved: Vec<Value>,
}
struct PushGuards {
    handler: u32,
    sites: Vec<Vec<GuardCase>>,
}

fn save_owners(out: &mut Stream, vars: &[Node], cases: &[&GuardCase]) -> Option<()> {
    let first = cases.first()?;
    if cases.iter().all(|case| case.saved == first.saved) {
        for (slot, &input) in first.saved.iter().enumerate() {
            out.emit(41, 0, input, (255, slot as u64));
        }
        return Some(());
    }
    // Only read a flag initialised on every path reaching this decision.
    let flag = (0..first.flags.len()).find(|&i| {
        cases.iter().all(|c| c.flags[i].is_some())
            && cases.iter().any(|c| c.flags[i] != first.flags[i])
    })?;
    let (yes, no): (Vec<_>, Vec<_>) = cases
        .iter()
        .copied()
        .partition(|c| c.flags[flag] == Some(1));
    if yes.is_empty() || no.is_empty() {
        return None;
    }
    let otherwise = out.label()?;
    let done = out.label()?;
    out.emit(21, otherwise, (vars[flag].scalar()?, 0), ZERO);
    save_owners(out, vars, &yes)?;
    out.emit(20, done, ZERO, ZERO);
    out.emit(0, otherwise, ZERO, ZERO);
    save_owners(out, vars, &no)?;
    out.emit(0, done, ZERO, ZERO);
    Some(())
}
fn push_sites<'t>(tcx: TyCtxt<'t>, b: &Body<'t>, handler: u32) -> Option<(PushGuards, Vec<Local>)> {
    if b.basic_blocks.len() > MAX_LABELS || b.local_decls.len() > 64 {
        return None;
    }
    let mut origins = vec![None; b.local_decls.len()];
    for (i, slot) in origins.iter_mut().enumerate().take(b.arg_count + 1).skip(2) {
        *slot = Some(Local::from_usize(i));
    }

    let mut paths = Vec::new();
    let mut work = vec![(START_BLOCK, origins, vec![None; b.local_decls.len()])];
    let mut visited = std::collections::BTreeSet::new();
    while let Some((current, mut origins, mut flags)) = work.pop() {
        if !visited.insert((current, origins.clone(), flags.clone())) {
            continue;
        }
        if visited.len() > MAX_OPS {
            return None;
        }
        let block = &b.basic_blocks[current];
        for stmt in &block.statements {
            let a = match &stmt.kind {
                StatementKind::StorageLive(l) | StatementKind::StorageDead(l) => {
                    flags[l.index()] = None;
                    if origins[l.index()].is_some() {
                        return None;
                    }
                    continue;
                }
                StatementKind::Intrinsic(i) if matches!(**i, NonDivergingIntrinsic::Assume(_)) => {
                    continue
                }
                StatementKind::Assign(a) => a,
                _ => return None,
            };
            let dst = a.0.as_local()?;
            if dst == RETURN_PLACE {
                continue;
            }
            if dst.index() <= b.arg_count {
                return None;
            }
            match &a.1 {
                Rvalue::Use(Operand::Constant(c), _) if b.local_decls[dst].ty.is_bool() => {
                    flags[dst.index()] = Some(c.const_.try_to_scalar_int()?.to_bits_unchecked());
                }
                Rvalue::Use(_, _) | Rvalue::BinaryOp(..)
                    if b.local_decls[dst].ty.is_integral() || b.local_decls[dst].ty.is_bool() =>
                {
                    flags[dst.index()] = None;
                }
                Rvalue::Use(Operand::Move(src), _) => {
                    let owner = origins[src.as_local()?.index()].take()?;
                    if origins[dst.index()].replace(owner).is_some() {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        match &block.terminator.kind {
            TerminatorKind::Call {
                args,
                unwind,
                target: Some(target),
                ..
            } if args.len() == 2 => {
                if args[0].node.place()?.as_local()?.index() != 1 {
                    return None;
                }
                let mut pending = origins.clone();
                let mut order = Vec::new();
                if args[1]
                    .node
                    .ty(&b.local_decls, tcx)
                    .needs_drop(tcx, ty::TypingEnv::fully_monomorphized())
                {
                    let Operand::Move(p) = &args[1].node else {
                        return None;
                    };
                    let i = p.as_local()?.index();
                    order.push(pending[i].take()?);
                    origins[i] = None;
                }
                match unwind {
                    UnwindAction::Continue => {}
                    UnwindAction::Cleanup(edge) => {
                        let mut next = *edge;
                        let mut budget = b.basic_blocks.len();
                        loop {
                            budget = budget.checked_sub(1)?;
                            let cleanup = &b.basic_blocks[next];
                            if !cleanup.is_cleanup || !cleanup.statements.is_empty() {
                                return None;
                            }
                            match &cleanup.terminator.kind {
                                TerminatorKind::UnwindResume => break,
                                TerminatorKind::Drop { place, target, .. } => {
                                    order.push(pending[place.as_local()?.index()].take()?);
                                    next = *target;
                                }
                                TerminatorKind::SwitchInt { discr, targets } => {
                                    next = targets.target_for_value(
                                        flags[discr.place()?.as_local()?.index()]?,
                                    );
                                }
                                _ => return None,
                            }
                        }
                    }
                    _ => return None,
                }
                if pending.iter().any(Option::is_some) {
                    return None;
                }

                paths.push((current, flags.clone(), order));
                work.push((*target, origins, flags));
            }
            TerminatorKind::Drop { place, target, .. } => {
                origins[place.as_local()?.index()].take()?;
                work.push((*target, origins, flags));
            }
            TerminatorKind::Goto { target, .. } => work.push((*target, origins, flags)),
            TerminatorKind::SwitchInt { discr, targets } => {
                let known = discr
                    .place()
                    .and_then(|p| p.as_local())
                    .and_then(|l| flags[l.index()]);
                if let Some(n) = known {
                    work.push((targets.target_for_value(n), origins, flags));
                } else {
                    for &target in targets.all_targets() {
                        if work.len() >= MAX_OPS {
                            return None;
                        }
                        work.push((target, origins.clone(), flags.clone()));
                    }
                }
            }
            TerminatorKind::Return if !origins.iter().any(Option::is_some) => {}
            _ => return None,
        }
    }
    // Keep one typed handler. No path may reorder unlike types or
    // silently leave an owned descriptor outside the checked drop tree.
    let layout = paths
        .iter()
        .find(|(_, _, order)| order.len() == b.arg_count - 1)?
        .2
        .clone();
    let mut sites = vec![Vec::new(); b.basic_blocks.len()];
    for (block, flags, order) in paths {
        let mut saved = vec![ZERO; layout.len()];
        let mut positions = layout.iter().enumerate();
        for owner in order {
            let (slot, _) =
                positions.find(|(_, arg)| b.local_decls[**arg].ty == b.local_decls[owner].ty)?;
            saved[slot] = (owner.index() as u32, 0);
        }
        sites[block.index()].push(GuardCase { flags, saved });
    }
    Some((PushGuards { handler, sites }, layout))
}

// The Win64 termination handler receives the address of a saved argument
// pointer. Only protect the growth call, before the vector owns the value.
pub fn guarded_push<'t>(
    tcx: TyCtxt<'t>,
    b: &Body<'t>,
    modes: &[&PassMode],
    targets: &[String],
    handler: u32,
) -> Option<(Vec<u32>, Vec<u32>)> {
    if !(2..=4).contains(&b.arg_count)
        || modes.len() != b.arg_count + 1
        || !matches!(modes, [PassMode::Ignore, PassMode::Direct(_), ..])
        || !modes[2..]
            .iter()
            .all(|m| matches!(m, PassMode::Indirect { .. }))
        || !b.local_decls[RETURN_PLACE].ty.is_unit()
    {
        return None;
    }
    let (guards, order) = push_sites(tcx, b, handler)?;
    let env = ty::TypingEnv::fully_monomorphized();
    let mut cleanup = Stream(vec![6, 0, 1, 1, 0]);
    cleanup.emit(0, 0, ZERO, ZERO);
    for (slot, arg) in order.into_iter().enumerate() {
        if !(2..=b.arg_count).contains(&arg.index()) {
            return None;
        }
        let owner = b.local_decls[arg].ty;
        let layout = tcx.layout_of(env.as_query_input(owner)).ok()?;
        if layout.size.bytes() != 24 || !owner.needs_drop(tcx, env) {
            return None;
        }
        let mut node = Node::layout(&LayoutCx::new(tcx, env), layout, 0, &mut 256)?;
        // Each complete drop ends its temporaries' lifetimes.
        cleanup.emit(47, 5, (1, 0), (255, 8 * slot as u64));
        let next = cleanup.label()?;
        if guards
            .sites
            .iter()
            .flatten()
            .any(|site| site.saved[slot] == ZERO)
        {
            cleanup.emit(277, next, (5, 0), ZERO);
        }
        let mut slots = 6..64;
        let mut fresh = || slots.next();
        node.leaves(&mut |w| {
            if w.width != 32 {
                return None;
            }
            w.slot = fresh()?;
            cleanup.emit(47, w.slot, (5, 0), (255, w.offset.into()));
            Some(())
        })?;
        // Prove the entire drop tree is supported before permitting an opaque move.
        release(tcx, targets, owner, &node, &mut cleanup, &mut fresh, next)?;
        cleanup.emit(0, next, ZERO, ZERO);
    }
    cleanup.emit(22, 0, ZERO, ZERO);
    if cleanup.0.len() > 5 + MAX_OPS * 8 {
        return None;
    }
    cleanup.0[1] = ((cleanup.0.len() - 5) / 8) as u32;
    Some((
        lower_inner(tcx, b, modes, targets, Some(guards))?,
        cleanup.0,
    ))
}

fn lower_inner<'t>(
    tcx: TyCtxt<'t>,
    b: &Body<'t>,
    modes: &[&PassMode],
    targets: &[String],
    guard: Option<PushGuards>,
) -> Option<Vec<u32>> {
    if modes.len() != b.arg_count + 1
        || b.basic_blocks.len() > MAX_LABELS
        || b.local_decls.len() > 64
    {
        return None;
    }
    let env = ty::TypingEnv::fully_monomorphized();
    let cx = LayoutCx::new(tcx, env);
    let mut out = Stream(vec![6, 0, 0, b.basic_blocks.len() as u32, 0]);
    let mut vars = Vec::new();
    let mut next = 5u32;
    let mut fresh = || {
        if next == 64 {
            return None;
        }
        next += 1;
        Some(next - 1)
    };
    let mut argc = 0;
    let mut budget = 256;
    let mut constants = constant_tuples(tcx, b);
    for (i, decl) in b.local_decls.iter().enumerate() {
        if i == 0 && matches!(modes[0], PassMode::Ignore) && decl.ty.is_unit() {
            vars.push(Node::default());
            continue;
        }
        if i > 0
            && matches!(modes.get(i), Some(PassMode::Ignore))
            && tcx
                .layout_of(env.as_query_input(decl.ty))
                .ok()?
                .size
                .bytes()
                == 0
            && !decl.ty.needs_drop(tcx, env)
        {
            vars.push(Node::default());
            continue;
        }
        // Inlined Vec::push leaves a push_mut result even when unused.
        // Keep its address in a local, without permitting arbitrary dereferences.
        if i>b.arg_count && matches!(decl.ty.kind(),ty::Ref(_,_,m) if m.is_mut())
            && b.basic_blocks.iter().any(|bb| matches!(&bb.terminator.kind,TerminatorKind::Call{destination,..} if destination.as_local().is_some_and(|v|v.index()==i))) {
            vars.push(Node{width:32,mode:256,slot:fresh()?,..Node::default()});
            continue;
        }
        if let Some(values) = constants[i].take() {
            vars.push(Node {
                constants: Some(values),
                ..Node::default()
            });
            continue;
        }
        // Writes through a reference must reach the caller. Only address
        // the descriptor after an explicit MIR dereference of this argument.
        if i > 0 && matches!(modes.get(i), Some(PassMode::Direct(_))) {
            if let Some(inner) = buffer_ref(tcx, decl.ty) {
                argc += 1;
                if argc > 4 {
                    return None;
                }
                let layout = tcx.layout_of(env.as_query_input(inner)).ok()?;
                let mut node = Node::layout(&cx, layout, 0, &mut budget)?;
                node.borrowed = true;
                node.leaves(&mut |v| {
                    v.slot = 0x80000000 | (v.offset << 8) | v.width | argc;
                    Some(())
                })?;
                vars.push(node);
                continue;
            }
        }
        let layout = tcx.layout_of(env.as_query_input(decl.ty)).ok()?;
        // push copies the low bits unchanged. Signed narrow arithmetic still
        // requires explicit extension and remains guarded by scalar::flags.
        let mut n = match decl.ty.kind() {
            ty::Int(ty::IntTy::I8 | ty::IntTy::I16) | ty::Char
                if i > 0 && matches!(modes.get(i), Some(PassMode::Direct(_))) =>
            {
                let (width, mode) = match layout.size.bytes() {
                    1 => (48, 0x800),
                    2 => (64, 0x1000),
                    4 => (16, 0),
                    _ => return None,
                };
                Node {
                    width,
                    mode,
                    ..Node::default()
                }
            }
            _ => Node::layout(&cx, layout, 0, &mut budget)?,
        };
        match modes.get(i).copied() {
            Some(PassMode::Cast {
                pad_i32_count: 0,
                cast,
            }) if cast.prefix.is_empty()
                && cast.rest.unit.kind == rustc_abi::RegKind::Integer
                && cast.rest.unit.size.bytes() <= 8
                && cast.rest.total <= cast.rest.unit.size
                && layout.size <= cast.rest.unit.size =>
            {
                let home = if i == 0 {
                    out.emit(257, 0, ZERO, ZERO);
                    0
                } else {
                    argc += 1;
                    argc
                };
                if home > 3 {
                    return None;
                }
                n.leaves(&mut |v| {
                    v.slot = 0x80000080 | (v.offset << 8) | v.width | home;
                    Some(())
                })?;
            }
            Some(PassMode::Indirect { .. }) => {
                argc += 1;
                if argc > 4 || n.fields.is_empty() {
                    return None;
                }
                n.leaves(&mut |v| {
                    v.slot = 0x80000000 | (v.offset << 8) | v.width | argc;
                    Some(())
                })?;
            }
            Some(PassMode::Pair(..)) => {
                let first = n.pair()?.0.offset;
                if i == 0 {
                    let second = fresh()?;
                    n.leaves(&mut |v| {
                        v.slot = if v.offset == first { 0 } else { second };
                        Some(())
                    })?;
                } else {
                    n.leaves(&mut |v| {
                        v.slot = argc + if v.offset == first { 1 } else { 2 };
                        Some(())
                    })?;
                    argc += 2;
                }
            }
            Some(PassMode::Direct(_)) => {
                n.scalar()?;
                if i != 0 {
                    if n.mode & 0x400 != 0 {
                        out.0[2] |= 256 << argc;
                    }
                    argc += 1;
                    n.slot = argc;
                    // Win64 callers may leave the upper argument bits unspecified.
                    let mask = match n.mode {
                        0x800 => Some(255),
                        0x1000 => Some(65535),
                        _ if decl.ty.is_bool() => Some(1),
                        _ => None,
                    };
                    if let Some(mask) = mask {
                        out.emit(5, argc, (argc, 0), (255, mask));
                    }
                }
            }
            Some(_) => return None,
            None => n.local_slots(&mut fresh)?,
        }
        if argc > 4 {
            return None;
        }
        // Incoming indirect data may be shared with a caller. Materialise a
        // private copy before any mutation, including writes through projections.
        if i > 0
            && i <= b.arg_count
            && b.basic_blocks.iter().any(|bb| {
                bb.statements
                    .iter()
                    .any(|s| matches!(&s.kind,StatementKind::Assign(a) if a.0.local.index()==i)
                        || matches!(&s.kind,StatementKind::SetDiscriminant{place,..} if place.local.index()==i))
            })
        {
            let original=n.clone();
            n.local_slots(&mut fresh)?;
            n.transfer(&original,&mut out)?;
        }
        vars.push(n);
    }
    let mut scratch = None;
    out.0[2] |= argc;
    for (id, bb) in b.basic_blocks.iter().enumerate() {
        out.emit(0, id as u32, ZERO, ZERO);
        // Normal edges cannot enter cleanup blocks. The only supported
        // destructor here delegates to the non-unwinding Global deallocator.
        if bb.is_cleanup {
            out.emit(50, 0, ZERO, ZERO);
            continue;
        }
        for stmt in &bb.statements {
            let a = match &stmt.kind {
                StatementKind::SetDiscriminant {
                    place: p,
                    variant_index: v,
                } => {
                    let dst = place(&vars, **p)?;
                    dst.write_tag(v.index(), &mut out)?;
                    continue;
                }
                StatementKind::Assign(a) => a,
                StatementKind::Intrinsic(intrinsic)
                    if matches!(**intrinsic, NonDivergingIntrinsic::Assume(_)) =>
                {
                    continue
                }
                StatementKind::StorageLive(_)
                | StatementKind::StorageAlloc(_)
                | StatementKind::StorageDead(_)
                | StatementKind::Nop => continue,
                _ => return None,
            };
            if a.0.as_local() == Some(RETURN_PLACE)
                && b.return_ty().is_unit()
                && matches!(a.1, Rvalue::Use(Operand::Constant(_), ..))
            {
                continue;
            }
            let dst = place(&vars, a.0)?;
            if dst.constants.is_some() {
                continue;
            }
            match &a.1 {
                Rvalue::Discriminant(p) => {
                    let source = place(&vars, *p)?;
                    if let Some(only) = source.single {
                        out.mov(dst, (255, source.fields.get(only)?.discriminant));
                        continue;
                    }
                    let tag = source.tag.as_ref()?;
                    if let Some((idx, invalid)) = source.niche {
                        let op = if idx == 0 { 14 } else { 13 };
                        out.emit(
                            op | if tag.width == 32 { 256 } else { 0 },
                            dst.scalar()?,
                            (tag.slot, 0),
                            (255, invalid),
                        );
                    } else {
                        out.mov(dst, (tag.slot, 0));
                    }
                }
                Rvalue::Use(op, _) => dst.assign(tcx, op, &vars, &mut out)?,
                Rvalue::UnaryOp(UnOp::PtrMetadata, Operand::Copy(p) | Operand::Move(p))
                    if slice_ty(p.ty(&b.local_decls, tcx).ty) =>
                {
                    let len = place(&vars, *p)?.fields.get(1)?;
                    out.mov(dst, (len.scalar()?, 0));
                }
                Rvalue::Cast(CastKind::Transmute, Operand::Copy(p) | Operand::Move(p), t)
                    if byte_slice(*t) && place(&vars, *p)?.text =>
                {
                    // str::as_bytes preserves both the address and the byte count.
                    dst.transfer(place(&vars, *p)?, &mut out)?;
                }
                Rvalue::Aggregate(k, fields)
                    if matches!(
                        **k,
                        AggregateKind::Tuple | AggregateKind::Array(..) | AggregateKind::Adt(..)
                    ) =>
                {
                    let dst = if dst.is_enum() {
                        let AggregateKind::Adt(_, v, ..) = **k else {
                            return None;
                        };
                        let payload = dst.fields.get(v.index())?;
                        dst.write_tag(v.index(), &mut out)?;
                        payload
                    } else {
                        dst
                    };
                    if dst.fields.len() != fields.len() {
                        return None;
                    }
                    for (to, op) in dst.fields.iter().zip(fields.iter()) {
                        to.assign(tcx, op, &vars, &mut out)?;
                    }
                }
                Rvalue::BinaryOp(op, args) => {
                    let m = flags(args.0.ty(&b.local_decls, tcx))?;
                    if m >= 0x800 {
                        return None;
                    }
                    let code = crate::scalar::binary(*op, m)?;
                    if code >= 32 {
                        return None;
                    }
                    out.emit(
                        code | m,
                        dst.scalar()?,
                        value(&vars, &args.0)?,
                        value(&vars, &args.1)?,
                    );
                }
                Rvalue::Cast(CastKind::IntToInt, op, t) => {
                    let m = flags(op.ty(&b.local_decls, tcx))?;
                    let to = flags(*t)?;
                    if to >= 0x800 {
                        out.emit(
                            5,
                            dst.scalar()?,
                            value(&vars, op)?,
                            (255, if to == 0x800 { 255 } else { 65535 }),
                        );
                        continue;
                    }
                    let code = if m == 0x200 && to & 256 != 0 {
                        30
                    } else {
                        1 | (m & to & 256)
                    };
                    out.emit(code, dst.scalar()?, value(&vars, op)?, ZERO);
                }
                _ => return None,
            }
        }
        match &bb.terminator.kind {
            TerminatorKind::Call {
                func,
                args,
                destination,
                target: Some(target),
                unwind,
                ..
            } if args.len() == 2 => {
                let saved = guard
                    .as_ref()
                    .map(|g| &g.sites[id])
                    .filter(|cases| !cases.is_empty());
                if saved.is_none() && !matches!(unwind, UnwindAction::Continue) {
                    return None;
                }
                let receiver = args[0].node.place()?.as_local()?;
                let owner = vars.get(receiver.index())?;
                if !owner.borrowed {
                    return None;
                }
                let home = owner.fields.get(1)?.slot & 15;
                let (size, align) = push_layout(
                    tcx,
                    func.ty(&b.local_decls, tcx),
                    b.local_decls[receiver].ty,
                    args[1].node.ty(&b.local_decls, tcx),
                )?;
                let dst = place(&vars, *destination)?.scalar()?;
                let append = if args[1].node.ty(&b.local_decls, tcx).needs_drop(tcx, env) {
                    if saved.is_none() || size != 24 {
                        return None;
                    }
                    let mut fields = Vec::new();
                    vars[args[1].node.place()?.as_local()?.index()]
                        .clone()
                        .leaves(&mut |w| {
                            fields.push((w.offset.into(), 8, (w.slot, 0)));
                            Some(())
                        })?;
                    Append {
                        fields,
                        result: dst,
                    }
                } else {
                    Append::read(&vars, &args[1].node, size, dst)?
                };
                if scratch.is_none() {
                    scratch = Some([fresh()?, fresh()?, fresh()?, fresh()?, fresh()?, fresh()?]);
                }
                if let Some(saved) = saved {
                    save_owners(&mut out, &vars, &saved.iter().collect::<Vec<_>>())?;
                    out.emit(44, 0, ZERO, ZERO);
                }
                out.grow(size, align, home, Some(append), scratch?)?;
                if saved.is_some() {
                    out.emit(45, 0, ZERO, ZERO);
                }
                out.emit(20, target.index() as u32, ZERO, ZERO);
            }
            TerminatorKind::Unreachable => out.emit(50, 0, ZERO, ZERO),
            TerminatorKind::Drop {
                place: p, target, ..
            } => {
                release(
                    tcx,
                    targets,
                    p.ty(&b.local_decls, tcx).ty,
                    place(&vars, *p)?,
                    &mut out,
                    &mut fresh,
                    target.index() as u32,
                )?;
            }
            TerminatorKind::Return => match modes[0] {
                PassMode::Ignore if b.return_ty().is_unit() => out.emit(22, 0, ZERO, ZERO),
                PassMode::Cast { .. } => out.emit(22, 0, (0, 0), ZERO),
                PassMode::Indirect { .. } => out.emit(22, 0, (1, 0), ZERO),
                PassMode::Pair(..) => {
                    let (a, c) = vars[0].pair()?;
                    out.emit(49, 0, (a.slot, 0), (c.slot, 0));
                }
                PassMode::Direct(_) => out.emit(22 | vars[0].mode, 0, (0, 0), ZERO),
                _ => return None,
            },
            TerminatorKind::Goto { target, .. } => out.emit(20, target.index() as u32, ZERO, ZERO),
            TerminatorKind::SwitchInt { discr, targets } => {
                let m = flags(discr.ty(&b.local_decls, tcx))?;
                if m & 0x400 != 0 {
                    return None;
                }
                for (n, to) in targets.iter() {
                    out.emit(
                        21 | (m & 256),
                        to.index() as u32,
                        value(&vars, discr)?,
                        (255, n.try_into().ok()?),
                    );
                }
                out.emit(20, targets.otherwise().index() as u32, ZERO, ZERO);
            }
            _ => return None,
        }
        if out.0.len() > 5 + MAX_OPS * 8 {
            return None;
        }
    }
    if let Some(PushGuards {
        handler: target, ..
    }) = guard
    {
        out.emit(43, 0, ZERO, (255, u64::from(target) << 32));
    }
    if out.0.len() > 5 + MAX_OPS * 8 {
        return None;
    }
    out.0[1] = ((out.0.len() - 5) / 8) as u32;
    Some(out.0)
}
