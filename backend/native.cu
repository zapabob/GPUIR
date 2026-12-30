// GPU instruction selection for Win64 leaf functions. No stack or nonvolatile registers.
#include <cuda_runtime.h>
#include <cstdint>
#include <cstdio>
#include <fcntl.h>
#include <io.h>
#include <vector>

struct Plan { uint32_t kind, a, b, c, op; };
struct Code {
    uint32_t size;
    uint8_t data[4096];
    __device__ void byte(unsigned v) {
        if (size < sizeof(data)) data[size] = static_cast<uint8_t>(v);
        ++size;
    }
    template<class... T> __device__ void emit(T... values) { (byte(values), ...); }
    __device__ void imm(unsigned v) { emit(v,v>>8,v>>16,v>>24); }
    #include "scalar.cuh"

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
__global__ void generate(const Plan* plans, Code* results, unsigned n,const unsigned* stream) {
    unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    if (i>=n) return;
    Code& code=results[i];
    code.size=0;
    if (plans[i].kind==6) code.scalar(plans[i],stream+plans[i].op);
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
}
static bool ok(cudaError_t status) {
    if (status==cudaSuccess) return true;
    fprintf(stderr,"GPUIR CUDA: %s\n",cudaGetErrorString(status));
    return false;
}
static bool valid_slot(unsigned s,unsigned argc) {
    return s<14 || ((s/16==1 || s/16==2) && (s&15)>0 && (s&15)<=argc);
}
int main() {
    _setmode(_fileno(stdin),_O_BINARY);
    _setmode(_fileno(stdout),_O_BINARY);
    unsigned n=0;
    if (fread(&n,sizeof(n),1,stdin)!=1) return 1;
    bool extended=(n&0x80000000)!=0;
    n&=0x7fffffff;
    if (!n || n>65535) return 1;
    std::vector<Plan> input(n);
    std::vector<Code> output(n);
    std::vector<unsigned> words;
    for (auto& p:input) {
        if (fread(&p,sizeof(Plan),1,stdin)!=1 || p.kind<1 || p.kind>6) return 1;
        if (p.kind!=6) continue;
        if (!extended || !p.a || p.a>96 || (p.b&255)>4 || p.b>0xf04 || !p.c || p.c>32) return 1;
        p.op=static_cast<unsigned>(words.size());
        words.resize(p.op+p.a*8);
        if (fread(words.data()+p.op,sizeof(unsigned)*8,p.a,stdin)!=p.a) return 1;
        unsigned labels=0;
        for (unsigned i=0;i<p.a;i++) {
            const unsigned* s=words.data()+p.op+i*8;
            unsigned op=s[0]&255;
            if (s[0]>1535 || (op>24 && op!=30)) return 1;
            if ((op==0 || op==20 || op==21) ? s[1]>=p.c : !valid_slot(s[1],p.b&255)) return 1;
            if ((!valid_slot(s[2],p.b&255) && s[2]!=255) || (!valid_slot(s[3],p.b&255) && s[3]!=255)) return 1;
            if (op==0 && s[1]!=labels++) return 1;
        }
        if (labels!=p.c) return 1;
    }
    unsigned* stream=nullptr;
    cudaDeviceProp device{};
    if (!ok(cudaGetDeviceProperties(&device,0))) return 2;
    fprintf(stderr,"GPUIR CUDA device=%s sm_%d%d\n",device.name,device.major,device.minor);
    Plan* plans=nullptr;
    Code* results=nullptr;
    if (!ok(cudaMalloc(&plans,n*sizeof(Plan)))) return 2;
    bool good=ok(cudaMalloc(&results,n*sizeof(Code))) &&
        ok(cudaMemcpy(plans,input.data(),n*sizeof(Plan),cudaMemcpyHostToDevice)) &&
        ok(cudaMemset(results,0,n*sizeof(Code)));
    if (good && !words.empty()) {
        const size_t bytes=words.size()*sizeof(unsigned);
        good=ok(cudaMalloc(&stream,bytes)) && ok(cudaMemcpy(stream,words.data(),bytes,cudaMemcpyHostToDevice));
    }
    if (good) {
        generate<<<(n+63)/64,64>>>(plans,results,n,stream);
        good=ok(cudaGetLastError()) &&
            ok(cudaMemcpy(output.data(),results,n*sizeof(Code),cudaMemcpyDeviceToHost));
    }
    if (stream) cudaFree(stream);
    if (results) cudaFree(results);
    cudaFree(plans);
    if (!good) return 2;
    for (const auto& c:output) {
        if (!c.size || c.size>sizeof(c.data)) return 3;
        if (fwrite(&c.size,sizeof(c.size),1,stdout)!=1 ||
            fwrite(c.data,1,c.size,stdout)!=c.size) return 4;
    }
    return fflush(stdout)!=0;
}
