// The first four words are saved in the caller's Win64 home space. The
// remaining words follow it, even when a pair straddles the register boundary.
__device__ void wide_incoming(bool rhs,unsigned location) {
    unsigned type=location>>16,off=location&65535;
    if (!type) {
        emit(rhs?0x4c:0x48,0x8b,rhs?0x84:0x8c,0x24);imm(off);
        emit(rhs?0x4c:0x48,0x8b,rhs?0x8c:0x94,0x24);imm(off+8);
        return;
    }
    // Extend directly into the operand pair without disturbing the other pair.
    unsigned width=(type-1)&3;
    bool sign=type>4;
    if (width<2) emit(0x48,0x0f,(sign?0xbe:0xb6)+width);
    else if (width==2 && !sign) byte(0x8b);
    else emit(0x48,width==2?0x63:0x8b);
    emit(0x84,0x24);imm(off);
    if (rhs) {
        emit(0x49,0x89,0xc0);
        if (sign) emit(0x49,0x89,0xc1,0x49,0xc1,0xf9,63);
        else emit(0x45,0x31,0xc9);
    } else {
        emit(0x48,0x89,0xc1);
        if (sign) emit(0x48,0x99);
        else emit(0x31,0xd2);
    }
}

// Each instruction carries two local numbers or 128-bit literals (slot 255).
// Leave bytes 112..119 free for the sign of a division result.
__device__ void wide_load(bool rhs,unsigned local,const unsigned* bits,const unsigned* slots) {
    if (local==255) {
        emit(rhs?0x49:0x48,rhs?0xb8:0xb9); imm(bits[0]); imm(bits[1]);
        emit(rhs?0x49:0x48,rhs?0xb9:0xba); imm(bits[2]); imm(bits[3]);
    } else if (slots[local]>=128) {
        wide_incoming(rhs,slots[local]+frame-120);
    } else if (slots[local]>=7) {
        wide_incoming(rhs,120+16*(slots[local]-7));
    } else {
        unsigned off=slots[local]*16;
        emit(rhs?0x4c:0x48,0x8b,rhs?0x44:0x4c,0x24,off);
        emit(rhs?0x4c:0x48,0x8b,rhs?0x4c:0x54,0x24,off+8);
    }
}

// Resolve loop-carried uses before assigning one stable location per local.
__device__ bool wide_slots(Plan p,const unsigned* stream,unsigned* slots,bool* store) {
    frame=120;
    // Reuse the output buffer until emission. Only one bit per definition
    // needs to survive the fixed point to suppress dead stores.
    Live* in=live;
    for (unsigned i=0;i<p.a;i++) in[i]=0;
    Live conflict[64]={};
    bool changed=true;
    for (unsigned pass=0;pass<=p.a && changed;pass++) {
        changed=false;
        for (unsigned i=p.a;i--;) {
            const unsigned* s=stream+12*i;
            Live out=i+1<p.a?in[i+1]:(p.c?0:1);
            if (s[0]==26) out=in[s[4]];
            if (s[0]==27) out=in[s[4]]|in[s[5]];
            if (s[0]==28) out=0;
            unsigned dst=s[1]&255;
            Live def=(s[0]<26 || s[0]>=29) && s[0]!=15 ? local_bit(dst) : 0;
            Live next=(out&~def)|local_bit(s[2])|local_bit(s[3]);
            if (next!=in[i]) {in[i]=next;changed=true;}
            store[i]=(out&def)!=0;
            if (out&def) conflict[dst]|=out&~def;
        }
    }
    // Any other live-in would read an uninitialised slot on some path.
    Live args=(~0ULL>>(63-p.b))&~1ULL;
    if (changed || (in[0]&~args)) return false;
    Live assigned=args, incoming=0;
    if (p.c==2) {
        // Only arguments assigned by MIR need local storage. Mutable inputs
        // live at entry must have distinct slots before the first instruction.
        incoming=args;
        for (unsigned i=0;i<p.a;i++) {
            const unsigned* s=stream+12*i;
            if ((s[0]<26 || s[0]>=29) && s[0]!=15) incoming&=~local_bit(s[1]&255);
        }
        unsigned off=128;
        for (unsigned v=1;v<=p.b;v++) {
            unsigned type=stream[12*p.a+v-1];
            if (incoming&local_bit(v)) slots[v]=off|(type<<16);
            else conflict[v]|=args&~local_bit(v);
            off+=type?8:16;
        }
        assigned=0;
    } else {slots[1]=0; slots[2]=1;}
    for (unsigned v=0;v<64;v++) {
        if ((assigned|incoming)&local_bit(v)) continue;
        Live avail=~0ULL;
        for (Live rest=assigned;rest;rest&=rest-1) {
            unsigned j=__ffsll(rest)-1;
            if ((conflict[v]&local_bit(j)) || (conflict[j]&local_bit(v)))
                avail&=~local_bit(slots[j]);
        }
        if (!avail) return false;
        slots[v]=__ffsll(avail)-1;
        if (slots[v]>=7) frame=wide_frame;
        assigned|=local_bit(v);
    }
    return true;
}

__device__ void wide_compare(unsigned op) {
    // Equal upper halves always require an unsigned low-half comparison.
    const unsigned cc[]={0x92,0x96,0x97,0x93,0x9c,0x9e,0x9f,0x9d};
    emit(0x4c,0x39,0xca,0x74,5,0x0f,cc[op-18],0xc0,0xeb,6);
    emit(0x4c,0x39,0xc1,0x0f,cc[(op-18)&3],0xc0);
    emit(0x0f,0xb6,0xc0,0x31,0xd2);
}

// Each narrow local holds its sign- or zero-extended value in RDX:RAX.
// Normalise after every assignment so wrapping occurs at the Rust width.
__device__ void wide_normalise(unsigned type) {
    if (!type) return;
    unsigned width=(type-1)&3;
    bool sign=type>4;
    if (width<2) emit(0x48,0x0f,(sign?0xbe:0xb6)+width,0xc0);
    else if (width==2) {
        if (sign) emit(0x48,0x63,0xc0);
        else emit(0x89,0xc0);
    }
    if (sign) emit(0x48,0x99);
    else emit(0x31,0xd2);
}

__device__ void wide_store(unsigned slot) {
    if (slot>=7) {
        unsigned off=120+16*(slot-7);
        emit(0x48,0x89,0x84,0x24);imm(off);
        emit(0x48,0x89,0x94,0x24);imm(off+8);
        return;
    }
    emit(0x48,0x89,0x44,0x24,16*slot,0x48,0x89,0x54,0x24,16*slot+8);
}

__device__ void wide_return() {
    if (frame==120) emit(0x48,0x83,0xc4,120);
    else {emit(0x48,0x81,0xc4);imm(frame);}
    byte(0xc3);
}

__device__ void wide_mul_overflow(bool sign) {
    // Work with magnitudes. Slot 112 is outside all seven live pairs.
    if (sign) {
        emit(0x48,0x89,0xd0,0x4c,0x31,0xc8,0x48,0x89,0x44,0x24,112);
        emit(0x48,0x89,0xc8,0x48,0x85,0xd2,0x79,10);
        negate_pair();
        emit(0x48,0x89,0xc1,0x4d,0x85,0xc9,0x79,10);
        emit(0x49,0xf7,0xd8,0x49,0x83,0xd1,0,0x49,0xf7,0xd9);
    }
    // Two nonzero upper halves already exceed 128 bits. Otherwise
    // there is at most one nonzero cross product to add to the high word.
    unsigned fail[5],n=0;
    emit(0x4d,0x89,0xc3,0x48,0x89,0xd0,0x4d,0x85,0xc9,0x74,11);
    emit(0x48,0x85,0xd2,0x75);fail[n++]=size;byte(0);
    emit(0x4c,0x89,0xc8,0x49,0x89,0xcb);
    emit(0x49,0xf7,0xe3,0x48,0x85,0xd2,0x75);fail[n++]=size;byte(0);
    emit(0x49,0x89,0xc3,0x48,0x89,0xc8,0x49,0xf7,0xe0);
    emit(0x4c,0x01,0xda,0x72);fail[n++]=size;byte(0);
    if (sign) {
        // A magnitude of exactly 2^127 fits only for a negative result.
        emit(0x79,15,0x48,0xd1,0xe2,0x48,0x09,0xc2,0x75);fail[n++]=size;byte(0);
        emit(0x80,0x7c,0x24,119,0,0x79);fail[n++]=size;byte(0);
    }
    emit(0x31,0xc0,0xeb,5);
    for (unsigned j=0;j<n;j++) if (fail[j]<capacity) dst[fail[j]]=uint8_t(size-fail[j]-1);
    byte(0xb8);imm(1);emit(0x31,0xd2);
}

__device__ void wide_checked(unsigned op) {
    if (op==33 || op==34) {wide_mul_overflow(op==34);return;}
    const bool flag=op>=35;
    const unsigned mode=op-(flag?35:29);
    const bool sign=mode>=2,sub=mode&1;
    wide(sub?2:1);
    // ADC/SBB on the upper word sets the full-width overflow and carry.
    if (flag) emit(0x0f,sign?0x90:0x92,0xc0,0x0f,0xb6,0xc0,0x31,0xd2);
    else if (sign) {
        // On overflow the wrapped sign is opposite to the required endpoint.
        emit(0x71,12,0x48,0xc1,0xfa,63,0x48,0x89,0xd0,0x48,0x0f,0xba,0xfa,63);
    } else if (sub) emit(0x73,4,0x31,0xc0,0x31,0xd2);
    else emit(0x73,6,0x48,0x19,0xc0,0x48,0x89,0xc2);
}

__device__ void wide_bits(unsigned op) {
    if (op==39 || op==40) {
        // Bit six swaps halves. SHLD/SHRD mask CL to the remaining six
        // bits, so counts of zero and multiples of 64 need no special shift.
        emit(0x48,0x89,0xc8,0x44,0x89,0xc1);
        emit(0xf6,0xc1,64,0x74,2,0x48,0x92);
        emit(0x49,0x89,0xc0);
        const unsigned shift=op==39?0xa5:0xad;
        emit(0x48,0x0f,shift,0xd0,0x4c,0x0f,shift,0xc2);
    } else if (op==41) {
        emit(0x48,0x89,0xd0,0x48,0x89,0xca);
        emit(0x48,0x0f,0xc8,0x48,0x0f,0xca);
    } else if (op==42 || op==43) {
        // Scan the significant half first. A second empty half contributes
        // another 64, even though x86 leaves the zero-input index undefined.
        emit(0x48,0x89,0xc8);
        if (op==42) emit(0x48,0x92);
        emit(0x45,0x31,0xc0,0x48,0x85,0xc0,0x75,9);
        emit(0x48,0x89,0xd0,0x41,0xb8);imm(64);
        byte(0xb9);imm(op==42?127:64);
        emit(0x48,0x0f,op==42?0xbd:0xbc,0xc0,0x0f,0x44,0xc1);
        if (op==42) emit(0x83,0xf0,63);
        emit(0x44,0x01,0xc0,0x31,0xd2);
    } else {
        // Consume both halves together without relying on optional POPCNT.
        emit(0x31,0xc0,0x45,0x31,0xc0,0x41,0xb9);imm(64);
        const unsigned loop=size;
        emit(0x48,0xd1,0xe9);
        if (op==44) emit(0x83,0xd0,0);
        else emit(0x49,0xd1,0xd0);
        emit(0x48,0xd1,0xea);
        if (op==44) emit(0x83,0xd0,0);
        else emit(0x48,0xd1,0xd0);
        emit(0x41,0xff,0xc9,0x75);byte(loop-size-1);
        emit(0x4c,0x89,0xc2);
    }
}

__device__ bool wide_sequence(Plan p,const unsigned* stream) {
    bool store[instruction_limit];
    unsigned slots[64];
    // Patch offsets only when the entire function fits the current allocation.
    uint16_t offset[instruction_limit],fix[instruction_limit];
    if (!wide_slots(p,stream,slots,store)) return false;
    if (frame==120) emit(0x48,0x83,0xec,120);
    else {emit(0x48,0x81,0xec);imm(frame);}
    if (p.c==2) {
        emit(0x48,0x89,0x8c,0x24);imm(frame+8);
        emit(0x48,0x89,0x94,0x24);imm(frame+16);
        emit(0x4c,0x89,0x84,0x24);imm(frame+24);
        emit(0x4c,0x89,0x8c,0x24);imm(frame+32);
        unsigned off=frame+8;
        for (unsigned v=1;v<=p.b;v++) {
            unsigned type=stream[12*p.a+v-1];
            if (slots[v]<64) {
                wide_incoming(false,off|(type<<16));
                emit(0x48,0x89,0xc8);
                wide_store(slots[v]);
            }
            off+=type?8:16;
        }
    } else {
        unsigned first=(p.c>>8)&255,second=p.c>>16;
        // A narrow first argument leaves RDX available to the second argument.
        // Save it before CQO or XOR EDX,EDX can overwrite it.
        if (p.b==2) {
            if (first) emit(0x48,0x89,0x54,0x24,16,0x4c,0x89,0x44,0x24,24);
            else emit(0x4c,0x89,0x44,0x24,16,0x4c,0x89,0x4c,0x24,24);
        }
        emit(0x48,0x89,0xc8);
        wide_normalise(first);
        wide_store(0);
        if (second) {
            emit(0x48,0x8b,0x44,0x24,16);
            wide_normalise(second);
            wide_store(1);
        }
    }
    for (unsigned i=0;i<p.a;i++) {
        const unsigned* s=stream+12*i;
        offset[i]=size;
        if (s[0]==26) {
            byte(0xe9);fix[i]=size;imm(0);continue;
        }
        wide_load(false,s[2],s+4,slots);
        if (s[0]==28) {
            emit(0x48,0x89,0xc8);wide_return();
            continue;
        }
        if (s[0]==15) {
            // assert(!cond). Its successor keeps all previously live slots.
            emit(0x84,0xc9,0x74,12);
            wide_panic(true);
            continue;
        }
        if (s[0]<41) wide_load(true,s[3],s+8,slots);
        if (s[0]==27) {
            emit(0x4c,0x31,0xc1,0x4c,0x31,0xca,0x48,0x09,0xd1);
            emit(0x0f,0x84);fix[i]=size;imm(0);byte(0xe9);imm(0);
            continue;
        }
        unsigned type=s[1]>>8,dst=s[1]&255;
        if (type && s[0]>=7 && s[0]<=9)
            emit(0x41,0x83,0xe0,(8u<<((type-1)&3))-1);
        if (s[0]>=39) wide_bits(s[0]);
        else if (s[0]>=29) wide_checked(s[0]);
        else if (s[0]>=18) wide_compare(s[0]);
        else if (s[0]==14 || s[0]==17) {
            // Equality over both halves, with a canonical zero-extended bool.
            emit(0x4c,0x31,0xc1,0x4c,0x31,0xca,0x48,0x09,0xd1);
            emit(0x0f,s[0]==14?0x94:0x95,0xc0,0x0f,0xb6,0xc0,0x31,0xd2);
        } else if (s[0]>=10) wide_div(s[0]>=12,s[0]&1,true);
        else wide(s[0]);
        wide_normalise(type);
        if (i+1==p.a || !store[i]) continue;
        wide_store(slots[dst]);
    }
    // MIR can place a cold block after the last return. Keep the required
    // terminal epilogue even when the final branch jumps backwards.
    if (!p.c || stream[12*(p.a-1)]!=28) wide_return();
    if (size>capacity) return size<=code_limit;
    for (unsigned i=0;i<p.a;i++) {
        const unsigned* s=stream+12*i;
        if (s[0]!=26 && s[0]!=27) continue;
        for (unsigned j=0;j<(s[0]==27?2u:1u);j++) {
            unsigned at=fix[i]+5*j, delta=offset[s[4+j]]-at-4;
            for (unsigned k=0;k<4;k++) this->dst[at+k]=uint8_t(delta>>(8*k));
        }
    }
    return true;
}
