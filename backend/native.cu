// GPU instruction selection for Win64 functions using volatile registers.
#include <cuda_runtime.h>
#include <bitset>
#include <cstdint>
#include <cstdio>
#include <fcntl.h>
#include <io.h>
#include <vector>

struct Plan { uint32_t kind, a, b, c, op; };
// Keep in step with backend/scalar.rs. The wire format is unchanged.
constexpr unsigned scalar_labels=128;
constexpr unsigned instruction_limit=512;
constexpr unsigned site_limit=48;
constexpr unsigned code_limit=32768;
// Batch size is at most 65535. The sum also fits the signed COFF text limit.
static_assert(65535ULL*code_limit<=0x7fffffff && code_limit<=UINT16_MAX);
// Keep the shadow, register save and guard areas at their existing offsets.
constexpr unsigned spill_frame=120+8*(64-12);
constexpr unsigned wide_frame=120+16*(64-7);
static_assert(spill_frame%16==8 && wide_frame%16==8);
#include "allocate.cuh"
static_assert(instruction_limit*sizeof(Live)==4096);
struct Code {
    uint32_t size;
    // A thread finishes liveness analysis before it writes the first byte.
    union {
        uint8_t data[4096];
        Live live[instruction_limit];
    };
    uint8_t* dst;
    unsigned capacity, start;
    unsigned site_count;
    unsigned sites[site_limit];
    __device__ void byte(unsigned v) {
        if (size < capacity) dst[size] = static_cast<uint8_t>(v);
        ++size;
    }
    template<class... T> __device__ void emit(T... values) { (byte(values), ...); }
    __device__ void imm(unsigned v) { emit(v,v>>8,v>>16,v>>24); }
    #include "scalar.cuh"
    #include "wide_div.cuh"

    // RCX:RDX (low first), R8:R9 -> RAX:RDX. Only the low 128 bits survive.
    __device__ void wide(unsigned op) {
        emit(0x48,0x89,0xc8); // rax = low
        if (op==6) {
            emit(0x49,0x0f,0xaf,0xd0); // rdx *= r8
            emit(0x4c,0x0f,0xaf,0xc9); // r9 *= rcx
            emit(0x49,0x01,0xd1);      // r9 += rdx
            emit(0x49,0xf7,0xe0);      // rdx:rax = rax * r8
            emit(0x4c,0x01,0xca);      // add cross terms to high half
        } else if (op>=7) {
            // SHLD/SHRD mask CL to six bits. Apply bit six separately.
            emit(0x44,0x89,0xc1,0xf6,0xc1,0x40); // ecx = r8d, test cl,64
            if (op==7) {
                emit(0x74,5,0x48,0x89,0xc2,0x31,0xc0); // high = low, low = 0
                emit(0x48,0x0f,0xa5,0xc2,0x48,0xd3,0xe0);
            } else {
                emit(0x74,op==9?7:5,0x48,0x89,0xd0); // low = high
                if (op==9) emit(0x48,0xc1,0xfa,63);
                else emit(0x31,0xd2);
                emit(0x48,0x0f,0xad,0xd0,0x48,0xd3,op==9?0xfa:0xea);
            }
        } else {
            const unsigned low[]={0,0x01,0x29,0x21,0x09,0x31};
            const unsigned high[]={0,0x11,0x19,0x21,0x09,0x31};
            emit(0x4c,low[op],0xc0,0x4c,high[op],0xca);
        }
    }
    #include "wide_sequence.cuh"

    // Sum a*i + b*step + c for i in 0..n, modulo 2^32.
    __device__ void sum(Plan p) {
        if (p.kind == 1) emit(0x41,0x89,0xd0); // r8d = n (two parameters)
        emit(0x8b,0x01); // eax = *rcx
        if (p.b) {
            emit(0x8b,0x12); // edx = *rdx
            if (p.b != 1) { emit(0x69,0xd2); imm(p.b); }
            if (p.c) { emit(0x81,0xc2); imm(p.c); }
        } else if (p.c) { byte(0xba); imm(p.c); }
        if (p.b || p.c) emit(0x41,0x0f,0xaf,0xd0,0x01,0xd0);
        if (p.a) {
            // Zero extend n, then use the full 64-bit unsigned product before halving.
            emit(0x45,0x89,0xc0,0x41,0x8d,0x50,0xff,0x49,0x0f,0xaf,0xd0,0x48,0xd1,0xea);
            if (p.a != 1) { emit(0x69,0xd2); imm(p.a); }
            emit(0x01,0xd0);
        }
        emit(0x89,0x01,0xc3);
    }
    __device__ void variant(unsigned arm) {
        byte(0xb8); imm(arm&1);
        switch (arm>>1) {
        case 0: emit(0x31,0xd2); break;
        case 1: emit(0x89,0xca); break;
        case 2: break;
        case 3: emit(0x29,0xd1,0x89,0xca); break;
        case 4: emit(0x01,0xca); break;
        }
        byte(0xc3);
    }
    __device__ void choice(Plan p) {
        emit(0x39,0xd1,0x70+(p.c^1));
        unsigned skip=size;
        byte(0);
        variant(p.a);
        data[skip]=static_cast<uint8_t>(size-skip-1);
        variant(p.b);
    }
    // r9d = x, eax = y. Both candidates depend only on the previous state.
    __device__ void pair(Plan p) {
        emit(0x44,0x8b,0x09,0x8b,0x02,0x45,0x85,0xc0,0x74);
        unsigned skip=size;
        byte(0);
        unsigned start=size;
        // r10d = x + a*y, r11d = b*y + x
        if (p.a==1 || p.a==2 || p.a==4 || p.a==8) {
            unsigned scale = p.a==1?0:p.a==2?1:p.a==4?2:3;
            emit(0x45,0x8d,0x14,(scale<<6)|1);
            // Index is RAX, base R9.
        } else {
            emit(0x44,0x69,0xd0); imm(p.a); emit(0x45,0x01,0xca);
        }
        if (p.b==3 || p.b==5 || p.b==9) {
            emit(0x44,0x8d,0x1c,p.b==3?0x40:p.b==5?0x80:0xc0);
        } else { emit(0x44,0x69,0xd8); imm(p.b); }
        emit(0x45,0x01,0xcb,0x41,0x39,0xc1); // add r11d,r9d; cmp r9d,eax
        emit(0x45,0x0f,0x40+p.c,0xca,0x41,0x0f,0x40+(p.c^1),0xc3);
        emit(0x41,0xff,0xc8,0x75);
        byte(start-size-1);
        data[skip]=static_cast<uint8_t>(size-skip-1);
        emit(0x44,0x89,0x09,0x89,0x02,0x44,p.op,0xc8,0xc3);
    }
};
__global__ void generate(const Plan* plans, Code* results, unsigned n,unsigned* stream,unsigned* needed,uint8_t* arena) {
    unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    if (i>=n) return;
    Code& code=results[i];
    if (arena && code.size<=sizeof(code.data)) return;
    code.capacity=arena?code.size:sizeof(code.data);
    code.dst=arena?arena+code.start:code.data;
    code.site_count=0;
    code.size=0;
    if (plans[i].kind==8) {
        Plan p=plans[i];
        if (!code.wide_sequence(p,stream+p.op)) code.size=0;
    }
    else if (plans[i].kind==7) {
        Plan p=plans[i];
        if (p.b==1) {
            const unsigned* k=stream+p.op;
            code.emit(0x49,0xb8);code.imm(k[0]);code.imm(k[1]);
            code.emit(0x49,0xb9);code.imm(k[2]);code.imm(k[3]);
        }
        if (p.a>=10) code.wide_div(p.a>=12,p.a&1);
        else {code.wide(p.a);code.byte(0xc3);}
    }
    else if (plans[i].kind==6) {
        auto instructions=stream+plans[i].op;
        // Reuse the instruction indices as byte offsets during the two output passes.
        unsigned labels[scalar_labels]={};
        code.live[0]=0;
        // The first pass rewrites the stream in place with physical slots.
        bool spilled=arena && code.frame==spill_frame;
        if (arena || allocate_slots(plans[i],instructions,labels,code.live,spilled))
            code.scalar(plans[i],instructions,labels,spilled);
    }
    else if (plans[i].kind==5) {
        Plan p=plans[i];
        if (p.a!=1) {code.emit(0x69,0xc9);code.imm(p.a);}
        if (p.b!=1) {code.emit(0x69,0xd2);code.imm(p.b);}
        code.emit(0x8d,0x04,0x11);
        if (p.c) {code.byte(0x05);code.imm(p.c);}
        code.byte(0xc3);
    }
    else if (plans[i].kind==4) code.choice(plans[i]);
    else if (plans[i].kind==3) code.pair(plans[i]);
    else code.sum(plans[i]);
    if (arena) {
        if (code.size!=code.capacity) code.size=0;
    } else if (code.size>code_limit) code.size=0;
    else if (code.size>sizeof(code.data)) code.start=atomicAdd(needed,code.size);
}
static bool ok(cudaError_t status) {
    if (status==cudaSuccess) return true;
    fprintf(stderr,"GPUIR CUDA: %s\n",cudaGetErrorString(status));
    return false;
}
#include "layout.cuh"
#include "coff.cuh"
static bool valid_slot(unsigned s,unsigned argc) {
    if (s<64) return true;
    if (local_ref(s)) return (s&~127u)==0x40000000u && (s&63)!=0;
    unsigned width=s&0x70, arg=s&15;
    if (!(s>>31) || width<16 || width>64 || arg>argc) return false;
    if (!(s&128)) return arg>0;
    unsigned bytes=width==16?4:width==32?8:width==48?1:2;
    return arg<4 && ((s>>8)&0x7fffff)+bytes<=8;
}
int main() {
    _setmode(_fileno(stdin),_O_BINARY);
    _setmode(_fileno(stdout),_O_BINARY);
    unsigned n=0;
    if (fread(&n,sizeof(n),1,stdin)!=1) return 1;
    const bool object=(n&0xf0000000u)==0xf0000000u;
    if (object) n&=~0x10000000u;
    const bool packed=(n&0xe0000000u)==0xe0000000u;
    if (packed) n&=~0x20000000u;
    bool extended=(n&0xc0000000u)==0xc0000000u;
    if (!extended && (n&0xc0000000u)) return 1;
    n&=0x3fffffffu;
    if (!n || n>65535) return 1;
    std::vector<Plan> input(n);
    std::vector<Code> output(packed ? 0 : n);
    std::vector<unsigned> words;
    for (auto& p:input) {
        if (fread(&p,sizeof(Plan),1,stdin)!=1 || p.kind<1 || p.kind>8) return 1;
        if (p.kind==8) {
            if (!extended || !p.a || p.a>instruction_limit || !p.b || p.b>63) return 1;
            const unsigned extra=p.c==2?p.b:0;
            if (!extra && (p.b>2 || (p.c && ((p.c&255)!=1 || ((p.c>>8)&255)>8 ||
                (p.c>>16)>(p.b==2?8u:0u))))) return 1;
            p.op=static_cast<unsigned>(words.size());
            words.resize(p.op+12*p.a+extra);
            unsigned* s=words.data()+p.op;
            if (fread(s,12*sizeof(unsigned),p.a,stdin)!=p.a) return 1;
            if (extra) {
                unsigned* types=s+12*p.a;
                if (fread(types,sizeof(unsigned),extra,stdin)!=extra) return 1;
                for (unsigned j=0;j<extra;j++) if (types[j]>8) return 1;
            }
            Live defined=p.b==1 ? 2 : 6;
            unsigned checks=0;
            for (unsigned j=0;j<p.a;++j,s+=12) {
                if (!s[0] || s[0]==16 || s[0]>45 || (s[1]&255)>=64 || (s[1]>>8)>8) return 1;
                if (s[0]>=41 && s[3]!=255) return 1;
                const bool control=s[0]>=26 && s[0]<=28;
                if ((control || s[0]==15 || s[0]>=29) && s[1]>=64) return 1;
                if (!p.c && (s[0]>=26 || (j+1==p.a && s[1]!=0))) return 1;
                if (p.c && j+1==p.a && !control) return 1;
                if (s[0]==26 && (s[4]>=p.a || s[2]!=255)) return 1;
                if (s[0]==27 && (s[4]>=p.a || s[5]>=p.a || s[2]>=64)) return 1;
                if (s[0]==28 && s[2]!=0) return 1;
                if (control && s[3]!=255) return 1;
                if (s[0]==15 && ++checks>site_limit) return 1;
                if (s[0]==15 && (s[1]!=s[2] || s[3]!=255 || j+1==p.a ||
                    (s[8]!=26 && s[8]!=27 && (s[8]<40 || s[8]>45)))) return 1;
                for (unsigned k=2;k<4;k++)
                    if (s[k]!=255 && (s[k]>=64 || (!p.c && !(defined&(1ULL<<s[k]))))) return 1;
                defined|=1ULL<<(s[1]&255);
            }
            continue;
        }
        if (p.kind==7) {
            if (!extended || p.a<1 || p.a>13 || p.b<1 || p.b>2 || (p.a>=10 && p.b!=2)) return 1;
            p.op=static_cast<unsigned>(words.size());
            words.resize(p.op+4);
            if (fread(words.data()+p.op,sizeof(unsigned),4,stdin)!=4) return 1;
            continue;
        }
        if (p.kind!=6) continue;
        if (!extended || !p.a || p.a>instruction_limit || (p.b&255)>4 ||
            (p.b>>16)>3 || !p.c || p.c>scalar_labels || p.c>p.a) return 1;
        p.op=static_cast<unsigned>(words.size());
        words.resize(p.op+p.a*8);
        if (fread(words.data()+p.op,sizeof(unsigned)*8,p.a,stdin)!=p.a) return 1;
        std::bitset<scalar_labels> labels;
        unsigned sites=0;
        for (unsigned i=0;i<p.a;i++) {
            const unsigned* s=words.data()+p.op+i*8;
            unsigned op=s[0]&255;
            if (op>62 || (op==29 && s[6]>8)) return 1;
            const bool arithmetic=(op>=2 && op<=11) || (op>=13 && op<=18) || (op>=32 && op<=36) || op>=61;
            if (arithmetic && (s[0]&0x1800)) {
                const unsigned width=s[0]&~0x2ffu;
                if (width!=0x800 && width!=0x1000) return 1;
            } else if ((s[0]&0xffff)>0x10ff) return 1;
            if (op==53 && s[1]!=1 && s[1]!=2 && s[1]!=4 && s[1]!=8) return 1;
            // Only the pinned Rust allocation runtime may be called here.
            if (op==52) {
                constexpr unsigned arity[]={0,2,2,3,4}; // shim, alloc, handle_error, dealloc, realloc
                if (!i || s[7]>=5 || s[6]!=arity[s[7]]) return 1;
            }
            if (op==51) {
                // A literal owns exactly its following data records. Reject
                // malformed lengths before the GPU skips over those records.
                if (s[4]>512 || s[2]!=255 || s[3]!=255) return 1;
                for (unsigned j=0;j<s[4];j+=8) {
                    const unsigned k=1+j/8;
                    if (i+k>=p.a) return 1;
                    const auto chunk=s+8*k;
                    const unsigned left=s[4]-j;
                    if (chunk[0]!=29 || chunk[6]!=(left<8?left:8)) return 1;
                }
            }
            if ((op==38 && (s[6]>4 || s[7]>0xfffffff)) || (op==39 && s[6]>3)) return 1;
            if ((op==40 || op==42 || op==43 || op==48) && (s[6]>4 || s[7]>=n)) return 1;
            if (op>=41 && op<=44 && s[6]>=3) return 1;
            if ((op==38 || (op>=40 && op<=53)) && s[0]!=op) return 1;
            if (op>=54) {
                const unsigned width=s[0]&~(op>=61?0x2ffu:255u);
                if (width!=0 && width!=256 && width!=0x800 && width!=0x1000) return 1;
                if (op>=56 && op<=60 && s[3]!=255) return 1;
            }
            if (((op>=25 && op<=28) || op==40 || op==52 || op==48 || (op>=42 && op<=45)) && ++sites>site_limit) return 1;
            if ((op==47 && s[6]>0x7fffff) || (op==48 && (s[4]>0x7fffff || s[5]>0x7fffff))) return 1;
            if (op==37 && (s[4]<5 || s[4]>8)) return 1;
            if (op>=25 && op<=28 && (!i || s[-8]!=31)) return 1;
            if ((op==23 || op==24) && (!(s[0]>>16) || (s[0]>>16)>(p.b&255))) return 1;
            if ((op==0 || op==20 || op==21 || (op>=25 && op<=27)) ? s[1]>=p.c : !valid_slot(s[1],p.b&255)) return 1;
            if ((!valid_slot(s[2],p.b&255) && s[2]!=255) || (!valid_slot(s[3],p.b&255) && s[3]!=255)) return 1;
            if (op==0) {
                if (labels[s[1]]) return 1;
                labels[s[1]]=true;
            }
        }
        if (labels.count()!=p.c) return 1;
    }
    unsigned* stream=nullptr;
    std::vector<unsigned> offsets{0};
    std::vector<uint8_t> names, image;
    Prefix total{};
    if (packed) {
        for (unsigned i=0;i<n;i++) {
            unsigned len=0;
            if (fread(&len,4,1,stdin)!=1 || !len || len>0x4000000-names.size()) return 1;
            const auto start=names.size();
            names.resize(start+len+1);
            if (fread(names.data()+start,1,len,stdin)!=len) return 1;
            offsets.push_back(unsigned(names.size()));
            if (names.size()>0x4000000) return 1;
        }
    }
    cudaDeviceProp device{};
    if (!ok(cudaGetDeviceProperties(&device,0))) return 2;
    fprintf(stderr,"GPUIR CUDA device=%s sm_%d%d\n",device.name,device.major,device.minor);
    Plan* plans=nullptr;
    Code* results=nullptr;
    if (!ok(cudaMalloc(&plans,n*sizeof(Plan)))) return 2;
    DeviceBuffer<uint8_t> arena;
    std::vector<uint8_t> extra;
    const size_t allocation=n*sizeof(Code)+sizeof(unsigned);
    bool good=ok(cudaMalloc(&results,allocation)) &&
        ok(cudaMemcpy(plans,input.data(),n*sizeof(Plan),cudaMemcpyHostToDevice)) &&
        ok(cudaMemset(results,0,allocation));
    if (good && !words.empty()) {
        const size_t bytes=words.size()*sizeof(unsigned);
        good=ok(cudaMalloc(&stream,bytes)) && ok(cudaMemcpy(stream,words.data(),bytes,cudaMemcpyHostToDevice));
    }
    if (good) {
        auto needed=reinterpret_cast<unsigned*>(results+n);
        unsigned bytes=0;
        generate<<<(n+63)/64,64>>>(plans,results,n,stream,needed,nullptr);
        good=ok(cudaGetLastError()) && ok(cudaMemcpy(&bytes,needed,sizeof(bytes),cudaMemcpyDeviceToHost));
        if (good && bytes) {
            good=bytes<=code_limit*n && arena.alloc(bytes);
            if (good) {
                generate<<<(n+63)/64,64>>>(plans,results,n,stream,needed,arena.p);
                good=ok(cudaGetLastError());
                if (good && !packed) {
                    extra.resize(bytes);
                    good=ok(cudaMemcpy(extra.data(),arena.p,bytes,cudaMemcpyDeviceToHost));
                }
            }
        }
        if (good && packed) {
            good=layout(results,offsets,names,image,total);
        } else if (good) {
            good=ok(cudaMemcpy(output.data(),results,n*sizeof(Code),cudaMemcpyDeviceToHost));
        }
    }
    if (stream) cudaFree(stream);
    if (results) cudaFree(results);
    cudaFree(plans);
    if (!good) return 2;
    if (total.invalid) return 3;
    // Reject the entire batch before publishing a header or any earlier function.
    for (const auto& c:output) {
        if (c.site_count>site_limit || !c.size || c.size>code_limit) return 3;
        if (c.size>sizeof(c.data) && size_t(c.start)+c.size>extra.size()) return 3;
    }
    if (object) {
        unsigned bytes=8+unsigned(image.size());
        if (fwrite(&bytes,4,1,stdout)!=1) return 4;
    }
    if (packed) {
        const unsigned header[]={total.text,total.names};
        if (fwrite(header,sizeof(header),1,stdout)!=1 ||
            fwrite(image.data(),1,image.size(),stdout)!=image.size()) return 4;
        fprintf(stderr,"GPUIR CUDA layout=%u\n",n);
    }
    for (const auto& c:output) {
        if (fwrite(&c.size,sizeof(c.size),1,stdout)!=1 ||
            (fwrite(c.size>sizeof(c.data)?extra.data()+c.start:c.data,1,c.size,stdout)!=c.size)) return 4;
        if (extended && (fwrite(&c.site_count,sizeof(unsigned),1,stdout)!=1 ||
            fwrite(c.sites,sizeof(unsigned),c.site_count,stdout)!=c.site_count)) return 4;
    }
    if (object && (fflush(stdout)!=0 || !finish_coff(n))) return 5;
    return fflush(stdout)!=0;
}
