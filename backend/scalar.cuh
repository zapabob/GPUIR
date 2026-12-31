// A non-leaf reserves 32 bytes of shadow space, eight spill slots and three guard slots.
unsigned frame;
__device__ void stack(unsigned prefix,unsigned op,unsigned modrm,unsigned offset) {
    if (frame) { emit(prefix,op,modrm+0x40,0x24);imm(frame+offset); }
    else emit(prefix,op,modrm,0x24,offset);
}
__device__ void preserve(bool restore) {
    for(unsigned i=0;i<4;i++) {
        emit(0x4c,restore?0x8b:0x89,0x44+i*8,0x24,32+i*8);
        emit(0x66,0x48,0x0f,restore?0x6e:0x7e);
        emit(0x44+i*8,0x24,64+i*8);
    }
}
// Packed aggregates occupy a register's home slot. Indirect arguments
// instead hold the address of the record there.
__device__ void field_base(unsigned slot) {
    unsigned arg=slot&15;
    if (slot&128) stack(0x48,0x8d,0x54,8+8*arg);
    else if (arg==4) emit(0x4c,0x89,0xc2);
    else stack(0x48,0x8b,0x54,8+8*arg);
}
__device__ void load_local(unsigned slot, unsigned reg) {
    if (slot>=12) {
        emit(reg>=8?0x4c:0x48,0x8b,0x84+((reg&7)<<3),0x24);
        imm(120+8*(slot-12));
    } else if (slot < 4) {
        stack(0x48,0x8b,0x44+(reg<<3),8+slot*8);
    } else if (slot < 8) {
        emit(0x49,0x8b,0xc0+(reg<<3)+slot-4);
    } else {
        emit(0x66,0x48,0x0f,0x7e,0xc0+((slot-8)<<3)+reg);
    }
}
__device__ void store_slot(unsigned slot, unsigned reg) {
    if (local_ref(slot)) {
        load_local(slot&63,2);
        if (slot&64) byte(0x48);
        emit(0x89,0x02+(reg<<3));
    } else if (slot>=12 && slot<64) {
        emit(reg>=8?0x4c:0x48,0x89,0x84+((reg&7)<<3),0x24);
        imm(120+8*(slot-12));
    } else if (slot>=64) {
        field_base(slot);
        unsigned width=slot&0x70;
        if (width==32) byte(0x48);
        if (width==64) byte(0x66);
        emit(width==48?0x88:0x89,0x82);imm((slot>>8)&0x7fffff);
    } else if (slot < 4) {
        stack(reg>=8?0x4c:0x48,0x89,0x44+((reg&7)<<3),8+slot*8);
    } else if (slot < 8) {
        emit(reg>=8?0x4d:0x49,0x89,0xc0+((reg&7)<<3)+slot-4);
    } else {
        emit(0x66,0x48,0x0f,0x6e,0xc0+((slot-8)<<3)+reg);
    }
}
__device__ void load_slot(unsigned slot, unsigned reg, const unsigned* literal) {
    if (slot==255) {
        emit(0x48,0xb8+reg);imm(literal[0]);imm(literal[1]);
    } else if (slot<64) {
        load_local(slot,reg);
    } else if (local_ref(slot)) {
        load_local(slot&63,2);
        if (slot&64) byte(0x48);
        emit(0x8b,0x02+(reg<<3));
    } else {
        field_base(slot);
        unsigned width=slot&0x70;
        if (width==32) byte(0x48);
        if (width>=48) emit(0x0f,width==48?0xb6:0xb7);
        else byte(0x8b);
        byte(0x82+(reg<<3));imm((slot>>8)&0x7fffff);
    }
}
// Use XMM4 and XMM5 as scratch. Unordered comparisons must follow Rust's NaN rules.
__device__ void floating(unsigned op,bool wide) {
    if (op==1) return;
    if (op==11) {emit(0x48,0x0f,0xba,0xf8,wide?63:31);return;}
    emit(0x66,0x48,0x0f,0x6e,0xe0,0x66,0x48,0x0f,0x6e,0xe9);
    if (op>=13 && op<=18) {
        if (wide) byte(0x66);
        emit(0x0f,0x2e,(op==15 || op==16)?0xec:0xe5);
        if (op==13 || op==14) {
            emit(0x0f,op==13?0x94:0x95,0xc0,0x0f,op==13?0x9b:0x9a,0xc2,op==13?0x20:0x08,0xd0);
        } else emit(0x0f,(op==15 || op==17)?0x97:0x93,0xc0);
        emit(0x0f,0xb6,0xc0);
    } else {
        emit(wide?0xf2:0xf3,0x0f,op==2?0x58:op==3?0x5c:op==4?0x59:0x5e,0xe5);
        emit(0x66,0x48,0x0f,0x7e,0xe0);
    }
}
__device__ void scalar(Plan p,const unsigned* stream,unsigned* offsets,bool spilled) {
    frame=0;
    for(unsigned i=0;i<p.a;i++) if (stream[i*8]==38 || stream[i*8]==52 || (stream[i*8]>=40 && stream[i*8]<=45)) frame=120;
    if (spilled) frame=spill_frame;
    // Near branches have a fixed width. The first pass determines every target.
    for (unsigned pass=0;pass<2;pass++) {
        size=0;
        site_count=0;
        if (spilled) {emit(0x48,0x81,0xec);imm(frame);}
        else if (frame) emit(0x48,0x83,0xec,frame);
        for (unsigned j=0;j<(p.b&255);j++) {
            if (p.b&(256u<<j)) {
                emit(0x66,0x48,0x0f,0x7e,0xc0+(j<<3));
                store_slot(j+1,0);
            } else store_slot(j+1,j<2?j+1:j+6);
        }
        for (unsigned i=0;i<p.a;i++) {
            const unsigned* s=stream+i*8;
            unsigned op=s[0]&255,d=s[1];
            bool wide=(s[0]&256)!=0,sign=(s[0]&512)!=0;
            if (op==0) {offsets[d]=size;continue;}
            if (op==20) {byte(0xe9);imm(offsets[d]-size-4);continue;}
            if (op==31) continue;
            if (op==44 || op==45) {
                // Windows tests the return PC against a half-open scope. Keep
                // even a diverging CALL's return address inside that scope.
                if (op==45) byte(0x90);
                sites[site_count++]=size;continue;
            }
            if (op==48) {
                // The pinned task lives in the first argument's home slot.
                // Poison it before transferring control to the saved guard's Drop.
                emit(0x48,0x8b,0x8a);imm(frame+16);
                emit(0xc6,0x81);imm(s[4]);byte(2);
                emit(0x48,0x81,0xc1);imm(s[5]);
                byte(0xe9);sites[site_count++]=size;imm(0);continue;
            }
            if (op==43) {
                // The termination handler receives the establisher frame in RDX.
                emit(0x48,0x8d,0x4a,96+8*s[6],0xe9);
                sites[site_count++]=size;imm(0);continue;
            }
            if (op==42) {
                preserve(false);
                emit(0x48,0x8d,0x4c,0x24,96+8*s[6],0xe8);
                sites[site_count++]=size;imm(0);
                preserve(true);continue;
            }
            if (op==37) {
                stack(0x48,0x8b,0x44,8*s[4]);
                store_slot(d,0);continue;
            }
            if (op==28) {
                // &str is RCX:RDX, with track_caller in R8. The terminating
                // jump skips the literal bytes placed after the instruction.
                emit(0x48,0x8d,0x0d);imm(17);byte(0xba);imm(s[4]);
                emit(0x4c,0x8d,0x05);imm(0);byte(frame?0xe8:0xe9);
                sites[site_count++]=size;imm(0);continue;
            }
            if (op==51) {
                // RIP-relative address of read-only UTF-8 data after the jump.
                emit(0x48,0x8d,0x05);imm(5);
                byte(0xe9);imm(s[4]);
                for (unsigned j=0;j<s[4];j+=8) {
                    const auto chunk=stream+8*(++i);
                    for (unsigned k=0;k<chunk[6];k++) byte(chunk[4+k/4]>>(8*(k%4)));
                }
                store_slot(d,0);continue;
            }
            if (op==29) {
                for (unsigned j=0;j<s[6];j++) byte(s[4+j/4]>>(8*(j%4)));
                continue;
            }
            load_slot(s[2],0,s+4);
            if (op==53) {
                // Store a primitive through a computed address, without
                // extending a narrow element into the following slot.
                load_slot(s[3],1,s+6);
                if (d==8) byte(0x48);
                if (d==2) byte(0x66);
                emit(d==1?0x88:0x89,0x08);
                continue;
            }
            if (op==47) {emit(0x48,0x8b,0x80);imm(s[6]);store_slot(d,0);continue;}
            if (op==41) {emit(0x48,0x89,0x44,0x24,96+8*s[6]);continue;}
            if (op==39) {
                emit(0x48,0x89,0x44,0x24,8*s[6]);continue;
            }
            if (op==38 || op==40 || op==52) {
                preserve(false);
                for (unsigned j=0;j<s[6];j++)
                    emit(j<2?0x48:0x4c,0x8b,0x44+8*(j<2?j+1:j-2),0x24,8*j);
                // A virtual call uses rustc's resolved method index in the vtable.
                if(op==40 || op==52) {byte(0xe8);sites[site_count++]=size;imm(0);}
                else if(s[7]) { emit(0xff,0x90);imm(8*s[7]); }
                else emit(0xff,0xd0);
                preserve(true);
                store_slot(d,0);continue;
            }
            if (op>=25 && op<=27) {
                // Only leaves may tail-jump to the panic runtime.
                if (op==25) {
                    load_slot(s[3],1,s+6);
                    emit(0x48,0x39,0xc8,0x0f,0x82);imm(offsets[d]-size-4);
                    emit(0x48,0x89,0xca,0x48,0x89,0xc1,0x4c,0x8d,0x05);
                } else {
                    emit(0x84,0xc0,0x0f,s[6]?0x85:0x84);imm(offsets[d]-size-4);
                    emit(0x48,0x8d,0x0d);
                }
                imm(0);byte(frame?0xe8:0xe9);sites[site_count++]=size;imm(0);
                continue;
            }
            if ((op==1 || op==30) && (s[0]&0x1800)) {
                // Canonicalise the low byte or word regardless of ABI padding.
                if (op==30) byte(0x48);
                emit(0x0f,(op==30?0xbe:0xb6)+unsigned((s[0]&0x1000)!=0),0xc0);
                store_slot(d,0);continue;
            }
            if (op>=54 && op<=60) {
                const unsigned bits=(s[0]&0x800)?8:(s[0]&0x1000)?16:wide?64:32;
                if (bits<32) emit(0x0f,bits==8?0xb6:0xb7,0xc0);
                if (op<=55) {
                    load_slot(s[3],1,s+6);
                    if (wide) byte(0x48);
                    if (bits==16) byte(0x66);
                    emit(bits==8?0xd2:0xd3,op==54?0xc0:0xc8);
                } else if (op==56) {
                    if (bits==16) emit(0x86,0xe0); // XCHG AL,AH
                    if (bits>=32) {
                        if (wide) byte(0x48);
                        emit(0x0f,0xc8);
                    }
                } else if (op<=58) {
                    // BSF and BSR leave the destination undefined for zero.
                    // Select the sentinel before converting a reverse index.
                    byte(0xb9);imm(op==57?2*bits-1:bits);
                    if (wide) byte(0x48);
                    emit(0x0f,op==57?0xbd:0xbc,0xc0,0x0f,0x44,0xc1);
                    if (op==57) emit(0x83,0xf0,bits-1);
                } else {
                    // Use baseline x86-64 even on targets without POPCNT.
                    emit(0x31,0xd2,0xb9);imm(bits);
                    const unsigned loop=size;
                    if (wide) byte(0x48);
                    emit(0xd1,0xe8);
                    if (op==59) emit(0x83,0xd2,0);
                    else {
                        if (wide) byte(0x48);
                        emit(0xd1,0xd2);
                    }
                    emit(0xff,0xc9,0x75);byte(loop-size-1);
                    emit(0x48,0x89,0xd0);
                }
                store_slot(d,0);continue;
            }
            const bool narrow=(s[0]&0x1800)!=0;
            const bool half=(s[0]&0x1000)!=0;
            if (op==61 || op==62) {
                load_slot(s[3],1,s+6);
                if (sign) {
                    // For either signed operation the left sign chooses the
                    // endpoint. Adding its sign bit to MAX yields MIN modulo 2^N.
                    const unsigned bit=wide?63:half?15:narrow?7:31;
                    if (wide) byte(0x48);
                    byte(0xba);imm(wide?0xffffffffu:(1u<<bit)-1);
                    if (wide) imm(0x7fffffff);
                    if (wide) byte(0x48);
                    emit(0x0f,0xba,0xe0,bit);
                    if (wide) byte(0x48);
                    emit(0x83,0xd2,0);
                } else {
                    emit(0x31,0xd2);
                    if (op==61) emit(0x48,0xff,0xca);
                }
                if (wide) byte(0x48);
                if (half) byte(0x66);
                emit((op==61?0x01:0x29)-unsigned(narrow && !half),0xc8);
                if (wide) byte(0x48);
                emit(0x0f,sign?0x40:0x42,0xc2);
                if (narrow) emit(0x0f,half?0xb7:0xb6,0xc0);
                store_slot(d,0);continue;
            }
            if (op==32 || op==33) {
                load_slot(s[3],1,s+6);
                if (narrow) {
                    // Widen both operands before DIV so AH never aliases the dividend.
                    const unsigned ext=(sign?0xbe:0xb6)+half;
                    emit(0x0f,ext,0xc0,0x0f,ext,0xc9);
                }
                if (sign) {if (wide) byte(0x48);byte(0x99);}
                else emit(0x31,0xd2);
                if (wide) byte(0x48);
                emit(0xf7,sign?0xf9:0xf1);
                if (op==33) emit(0x48,0x89,0xd0);
                if (narrow) emit(0x0f,half?0xb7:0xb6,0xc0);
                store_slot(d,0);continue;
            }
            if (op>=34 && op<=36) {
                load_slot(s[3],1,s+6);
                // OF and CF must come from the original Rust operand width.
                if (wide) byte(0x48);
                if (half) byte(0x66);
                const unsigned small=narrow && !half;
                if (op==36) emit(0xf7-small,sign?0xe9:0xe1);
                else emit((op==34?0x01:0x29)-small,0xc8);
                emit(0x0f,sign?0x90:0x92,0xc0,0x0f,0xb6,0xc0);
                store_slot(d,0);continue;
            }
            if (op==23 || op==24) {
                if (op==24) load_slot(s[3],1,s+6);
                load_slot(s[0]>>16,2,s+4);
                if (s[0]&0x1800) {
                    bool word=(s[0]&0x1000)!=0;
                    if (op==23) emit(0x0f,word?0xb7:0xb6,0x04);
                    else {if (word) byte(0x66);emit(word?0x89:0x88,0x0c);}
                    byte(word?0x42:0x02);
                } else {
                    if (wide) byte(0x48);
                    emit(op==23?0x8b:0x89,op==23?0x04:0x0c,wide?0xc2:0x82);
                }
                if (op==23) store_slot(d,0);
                continue;
            }
            // An invalid discriminant must never fall through to a neighbouring arm.
            if (op==50) {emit(0x0f,0x0b);continue;}
            if (op==22 || op==46 || op==49) {
                // Rust scalar pairs use RAX:RDX. Poll<u32> only needs EAX:EDX.
                if (op==49) {load_slot(s[3],1,s+6);emit(0x48,0x89,0xca);}
                if (op==46) {load_slot(s[3],1,s+6);emit(0x89,0xca);}
                if (s[0]&1024) emit(0x66,0x48,0x0f,0x6e,0xc0);
                if (spilled) {emit(0x48,0x81,0xc4);imm(frame);}
                else if (frame) emit(0x48,0x83,0xc4,frame);
                byte(0xc3);continue;
            }
            if (op==30) {emit(0x48,0x63,0xc0);store_slot(d,0);continue;}
            if ((op>=2 && op<=9) || (op>=13 && op<=19) || op==21) load_slot(s[3],1,s+6);
            if (s[0]&1024) {floating(op,wide);store_slot(d,0);continue;}
            if (narrow && (op==8 || op==9)) {
                emit(0x83,0xe1,half?15:7);
                emit(0x0f,((op==9 && sign)?0xbe:0xb6)+half,0xc0);
            }
            if (wide && op!=1) byte(0x48);
            switch(op) {
            case 1: if (!wide) emit(0x89,0xc0);break;
            case 2: emit(0x01,0xc8);break;
            case 3: emit(0x29,0xc8);break;
            case 4: emit(0x0f,0xaf,0xc1);break;
            case 5: emit(0x21,0xc8);break;
            case 6: emit(0x09,0xc8);break;
            case 7: emit(0x31,0xc8);break;
            case 8: emit(0xd3,0xe0);break;
            case 9: emit(0xd3,sign?0xf8:0xe8);break;
            case 10: emit(0xf7,0xd0);break;
            case 11: emit(0xf7,0xd8);break;
            case 12: emit(0x83,0xf0,1);break;
            case 21: emit(0x39,0xc8,0x0f,0x84);imm(offsets[d]-size-4);continue;
            default: {
                unsigned cc=op==13?4:op==14?5:op==15?(sign?12:2):op==16?(sign?14:6):
                            op==17?(sign?15:7):(sign?13:3);
                if (half) byte(0x66);
                emit(narrow && !half?0x38:0x39,0xc8,0x0f,0x90+cc,0xc0,0x0f,0xb6,0xc0);
            }
            }
            if (narrow && op>=2 && op<=11) emit(0x0f,half?0xb7:0xb6,0xc0);
            store_slot(d,0);
        }
        // A final backwards jump may be the last instruction in layout order.
        byte(0xc3);
    }
}
