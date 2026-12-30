// Each prefix stores text bytes in the low half and long-name bytes in
// the high half. At most 65535 functions of 32768 bytes cannot carry.
#include <cub/device/device_scan.cuh>
using Prefix = unsigned long long;
__global__ void measure(const Code* code, const unsigned* offsets, Prefix* sizes, unsigned n) {
    const unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    if (i>n) return;
    if (i==n) { sizes[i]=0; return; }
    const unsigned bytes=offsets[i+1]-offsets[i];
    const unsigned len=code[i].size;
    sizes[i]=(bytes>9 ? Prefix(bytes)<<32 : 0) |
        (len<=code[i].capacity ? (len+15)&~15u : 0);
}
__device__ void put_word(uint8_t* dst, unsigned v) {
    for (int i=0;i<4;i++) dst[i]=uint8_t(v>>(8*i));
}
__global__ void assemble(const Code* code, const unsigned* offsets, const uint8_t* names,
                         const Prefix* pos, uint8_t* image, unsigned n) {
    const unsigned i=blockIdx.x;
    const unsigned lane=threadIdx.x;
    const unsigned start=unsigned(pos[i]), end=unsigned(pos[i+1]);
    const unsigned len=code[i].size;
    for (unsigned k=lane;k<end-start;k+=blockDim.x)
        image[start+k]=k<len ? code[i].dst[k] : 0xcc;
    auto symbols=image+unsigned(pos[n]);
    auto strings=symbols+18*n;
    auto sym=symbols+18*i;
    const unsigned bytes=offsets[i+1]-offsets[i];
    const unsigned off=4+unsigned(pos[i]>>32);
    if (!lane) {
        if (!i) put_word(strings,4+unsigned(pos[n]>>32));
        for (unsigned k=0;k<8;k++) sym[k]=bytes<=9 && k+1<bytes ? names[offsets[i]+k] : 0;
        if (bytes>9) put_word(sym+4,off);
        put_word(sym+8,start);
        put_word(sym+12,0x00200001); // section one, function
        sym[16]=2; sym[17]=0;
    }
    if (bytes>9)
        for (unsigned k=lane;k<bytes;k+=blockDim.x) strings[off+k]=names[offsets[i]+k];
}
template<class T> struct DeviceBuffer {
    T* p=nullptr;
    bool alloc(size_t n) { return ok(cudaMalloc(&p,n*sizeof(T))); }
    ~DeviceBuffer() { if (p) cudaFree(p); }
};
static bool layout(const Code* code, const std::vector<unsigned>& offsets,
                   const std::vector<uint8_t>& names, std::vector<uint8_t>& out, Prefix& total) {
    const unsigned n=unsigned(offsets.size()-1);
    DeviceBuffer<unsigned> index;
    DeviceBuffer<uint8_t> src, image, scratch;
    DeviceBuffer<Prefix> pos;
    if (!index.alloc(n+1) || !src.alloc(names.size()) || !pos.alloc(n+1) ||
        !ok(cudaMemcpy(index.p,offsets.data(),(n+1)*4,cudaMemcpyHostToDevice)) ||
        !ok(cudaMemcpy(src.p,names.data(),names.size(),cudaMemcpyHostToDevice))) return false;
    measure<<<(n+128)/128,128>>>(code,index.p,pos.p,n);
    size_t temp=0;
    if (!ok(cudaGetLastError()) ||
        !ok(cub::DeviceScan::ExclusiveSum(nullptr,temp,pos.p,pos.p,n+1)) ||
        !scratch.alloc(temp) ||
        !ok(cub::DeviceScan::ExclusiveSum(scratch.p,temp,pos.p,pos.p,n+1)) ||
        !ok(cudaMemcpy(&total,pos.p+n,sizeof(total),cudaMemcpyDeviceToHost))) return false;
    if (unsigned(total)>code_limit*n || (total>>32)>names.size()) return false;
    out.resize(unsigned(total)+18*n+4+unsigned(total>>32));
    if (!image.alloc(out.size())) return false;
    assemble<<<n,128>>>(code,index.p,src.p,pos.p,image.p,n);
    return ok(cudaGetLastError()) &&
        ok(cudaMemcpy(out.data(),image.p,out.size(),cudaMemcpyDeviceToHost));
}
