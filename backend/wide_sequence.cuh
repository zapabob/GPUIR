// Each instruction carries two local numbers or 128-bit literals (slot 255).
// The seven pairs fit the same 120-byte frame as the scalar unwind records.
__device__ void wide_load(bool rhs,unsigned local,const unsigned* bits,const unsigned* slots) {
    if (local==255) {
        emit(rhs?0x49:0x48,rhs?0xb8:0xb9); imm(bits[0]); imm(bits[1]);
        emit(rhs?0x49:0x48,rhs?0xb9:0xba); imm(bits[2]); imm(bits[3]);
    } else {
        unsigned off=slots[local]*16;
        emit(rhs?0x4c:0x48,0x8b,rhs?0x44:0x4c,0x24,off);
        emit(rhs?0x4c:0x48,0x8b,rhs?0x4c:0x54,0x24,off+8);
    }
}

__device__ bool wide_sequence(Plan p,const unsigned* stream) {
    Live after[48],live=1; // local zero is the result
    for (unsigned i=p.a;i--;) {
        const unsigned* s=stream+12*i;
        after[i]=live;
        live=(live & ~local_bit(s[1])) | local_bit(s[2]) | local_bit(s[3]);
    }
    unsigned slots[64]={};
    slots[2]=1;
    emit(0x48,0x83,0xec,120);
    emit(0x48,0x89,0x4c,0x24,0,0x48,0x89,0x54,0x24,8);
    if (p.b==2) emit(0x4c,0x89,0x44,0x24,16,0x4c,0x89,0x4c,0x24,24);
    for (unsigned i=0;i<p.a;i++) {
        const unsigned* s=stream+12*i;
        wide_load(false,s[2],s+4,slots);
        if (s[0]==15) {
            // assert(!cond). Its successor keeps all previously live slots.
            emit(0x84,0xc9,0x74,12);
            wide_panic(true);
            continue;
        }
        wide_load(true,s[3],s+8,slots);
        if (s[0]==14) {
            // Equality over both halves, with a canonical zero-extended bool.
            emit(0x4c,0x31,0xc1,0x4c,0x31,0xca,0x48,0x09,0xd1);
            emit(0x0f,0x94,0xc0,0x0f,0xb6,0xc0,0x31,0xd2);
        } else if (s[0]>=10) wide_div(s[0]>=12,s[0]&1,true);
        else wide(s[0]);
        if (i+1==p.a || !(after[i]&local_bit(s[1]))) continue;
        // Both sources are in registers. Reuse a dying source even for x=x+y.
        unsigned free_slots=0x7f;
        for (Live rest=after[i]&~local_bit(s[1]);rest;rest&=rest-1)
            free_slots &= ~(1u<<slots[__ffsll(rest)-1]);
        if (!free_slots) return false;
        unsigned slot=__ffs(free_slots)-1;
        slots[s[1]]=slot;
        emit(0x48,0x89,0x44,0x24,16*slot,0x48,0x89,0x54,0x24,16*slot+8);
    }
    emit(0x48,0x83,0xc4,120,0xc3);
    return true;
}
