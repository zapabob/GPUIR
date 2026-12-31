#include <cub/device/device_scan.cuh>
// Each sum fits in 32 bits for the protocol's 65535-function batch limit.
struct Prefix { unsigned text, names, records, invalid; };
struct AddPrefix {
    __host__ __device__ Prefix operator()(Prefix a, Prefix b) const {
        return {a.text+b.text,a.names+b.names,a.records+b.records,a.invalid+b.invalid};
    }
};
__global__ void measure(const Code* code, const unsigned* offsets, Prefix* sizes, unsigned n) {
    const unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    if (i>n) return;
    if (i==n) { sizes[i]={}; return; }
    const unsigned bytes=offsets[i+1]-offsets[i];
    const unsigned len=code[i].size;
    const unsigned sites=code[i].site_count;
    if (!len || len>code_limit || len>code[i].capacity || sites>site_limit) {
        sizes[i]={0,0,0,1};
        return;
    }
    sizes[i]={(len+15)&~15u,bytes>9 ? bytes : 0,8+4*sites,0};
}
__device__ void put_word(uint8_t* dst, unsigned v) {
    for (int i=0;i<4;i++) dst[i]=uint8_t(v>>(8*i));
}
__global__ void assemble(const Code* code, const unsigned* offsets, const uint8_t* names,
                         const Prefix* pos, uint8_t* image, unsigned n) {
    const unsigned i=blockIdx.x;
    const unsigned lane=threadIdx.x;
    const unsigned start=pos[i].text, end=pos[i+1].text;
    const unsigned len=code[i].size;
    for (unsigned k=lane;k<end-start;k+=blockDim.x)
        image[start+k]=k<len ? code[i].dst[k] : 0xcc;
    auto symbols=image+pos[n].text;
    auto strings=symbols+18*n;
    auto sym=symbols+18*i;
    const unsigned bytes=offsets[i+1]-offsets[i];
    const unsigned off=4+pos[i].names;
    // The string table can end at any byte boundary.
    auto record=strings+4+pos[n].names+pos[i].records;
    for (unsigned k=lane;k<code[i].site_count;k+=blockDim.x)
        put_word(record+8+4*k,code[i].sites[k]);
    if (!lane) {
        if (!i) put_word(strings,4+pos[n].names);
        put_word(record,len);
        put_word(record+4,code[i].site_count);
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
        !ok(cub::DeviceScan::ExclusiveScan(nullptr,temp,pos.p,pos.p,AddPrefix{},Prefix{},n+1)) ||
        !scratch.alloc(temp) ||
        !ok(cub::DeviceScan::ExclusiveScan(scratch.p,temp,pos.p,pos.p,AddPrefix{},Prefix{},n+1)) ||
        !ok(cudaMemcpy(&total,pos.p+n,sizeof(total),cudaMemcpyDeviceToHost))) return false;
    if (total.invalid) return true; // Caller reports a rejected batch before writing any bytes.
    if (total.text>code_limit*n || total.names>names.size() ||
        total.records<8*n || total.records>(8+4*site_limit)*n) return false;
    out.resize(size_t(total.text)+18*n+4+total.names+total.records);
    if (!image.alloc(out.size())) return false;
    assemble<<<n,128>>>(code,index.p,src.p,pos.p,image.p,n);
    return ok(cudaGetLastError()) &&
        ok(cudaMemcpy(out.data(),image.p,out.size(),cudaMemcpyDeviceToHost));
}
