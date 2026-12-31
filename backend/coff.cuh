// V4 second phase. The host resolves Rust symbols after inspecting code sites.
// Independent threads write disjoint COFF records, including unaligned fixups.
struct Tables {
    unsigned text, info, calls, panics, frames, handlers, ranges;
    __host__ __device__ unsigned header() const { return frames ? 144 : 64; }
    __host__ __device__ unsigned relocs() const { return calls+3*panics; }
    __host__ __device__ unsigned xbytes(unsigned spills) const { return frames ? 8+8*((spills&1)+(spills>>1))+16*(handlers+ranges) : 0; }
    __host__ __device__ unsigned xrefs() const { return handlers+3*ranges; }
    __host__ __device__ unsigned size(unsigned spills) const {
        return header()+10*relocs()+42*frames+xbytes(spills)+10*xrefs();
    }
};
__device__ void fix(uint8_t* dst,unsigned offset,unsigned sym,unsigned kind=3) {
    put_word(dst,offset);
    put_word(dst+4,sym);
    dst[8]=uint8_t(kind);
    dst[9]=0;
}
__device__ void section(uint8_t* h,const char* name,unsigned bytes,unsigned pos,unsigned refs,unsigned flags) {
    for (unsigned i=0;name[i];i++) h[i]=name[i];
    put_word(h+16,bytes);
    put_word(h+20,pos);
    if (refs) {
        put_word(h+24,pos+bytes);
        put_word(h+32,refs);
    }
    put_word(h+36,flags);
}
__device__ void prologue(uint8_t* p,bool cleanup,unsigned large=0) {
    if (large) {
        // UWOP_ALLOC_LARGE takes two slots, including the scaled frame size.
        put_word(p,cleanup ? 0x00020711 : 0x00020701);
        put_word(p+4,0x0107|(((large==2?wide_frame:spill_frame)/8)<<16));
        return;
    }
    // SUB RSP,120 occupies four bytes. UWOP_ALLOC_SMALL encodes (120-8)/8.
    put_word(p,cleanup ? 0x00010411 : 0x00010401);
    put_word(p+4,0xe204);
}
// Low word counts scope ranges, high word counts handlers. Even 21844
// frames of 48 ranges cannot carry into the handler count.
using ScopeOffset = unsigned long long;
constexpr unsigned bad_record=4;
__global__ void check_records(Tables t,unsigned n,unsigned stride,const unsigned* req,
                              ScopeOffset* offsets,unsigned* status) {
    const unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    unsigned flags=0;
    if (i<t.calls && (req[2*i]>=t.text || req[2*i+1]>=t.info)) flags=bad_record;
    if (i<t.panics) {
        const auto p=req+2*t.calls+4*i;
        if (p[0]<5 || p[0]>=t.text || p[1]>=t.info || p[2]>=t.info || p[3]>=t.text)
            flags=bad_record;
    }
    if (i<t.frames) {
        const auto f=req+2*t.calls+4*t.panics+stride*i;
        const unsigned scopes=f[2]&0x3fffffffu;
        const unsigned kind=f[2]>>30;
        if (kind==3 || (kind==1 && scopes) || f[0]>=n || !f[1] ||
            f[1]>code_limit || scopes>48) flags|=bad_record;
        flags|=(kind>>1)|((kind&1)<<1);
        offsets[i]=scopes<=48 ? scopes+(ScopeOffset(scopes!=0)<<32) : 0;
        // Legacy senders include their own prefixes. Check each adjacent
        // pair independently, including the initial zero and final totals.
        if (stride==5) {
            const unsigned h=i+1<t.frames ? f[8] : t.handlers;
            const unsigned r=i+1<t.frames ? f[9] : t.ranges;
            if ((!i && (f[3] || f[4])) || f[3]>t.handlers || f[4]>t.ranges ||
                f[3]+(scopes!=0)!=h || f[4]+scopes!=r) flags|=bad_record;
        }
    }
    if (flags) atomicOr(status,flags);
}
__global__ void coff(Tables t,unsigned spills,const unsigned* requests,uint8_t* out,
                     unsigned stride,const ScopeOffset* offsets) {
    const unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    auto rel=out+t.header();
    auto pdata=rel+10*t.relocs();
    auto prel=pdata+12*t.frames;
    auto xdata=prel+30*t.frames;
    auto xrel=xdata+t.xbytes(spills);
    if (!i) {
        put_word(out,t.frames ? 0x38664 : 0x18664);
        put_word(out+8,t.size(spills)+t.text);
        put_word(out+12,t.info+unsigned(t.frames!=0)+unsigned(t.handlers!=0));
        section(out+20,".text",t.text,t.header(),t.relocs(),0x60500020);
        if (t.frames) {
            const unsigned pos=t.header()+t.text+10*t.relocs();
            section(out+60,".pdata",12*t.frames,pos,3*t.frames,0x40300040);
            section(out+100,".xdata",t.xbytes(spills),pos+42*t.frames,t.xrefs(),0x40300040);
            prologue(xdata,false);
            if (spills&1) prologue(xdata+t.xbytes(0),false,1);
            if (spills&2) prologue(xdata+t.xbytes(spills&1),false,2);
        }
    }
    if (i<t.calls) fix(rel+10*i,requests[2*i],requests[2*i+1],4);
    if (i<t.panics) {
        const auto p=requests+2*t.calls+4*i;
        auto r=rel+10*t.calls+30*i;
        fix(r,p[0]-5,p[2],4);
        fix(r+10,p[0],p[1],4);
        fix(r+20,p[3],p[2],1);
    }
    if (i>=t.frames) return;
    const auto frames=requests+2*t.calls+4*t.panics;
    const auto f=frames+stride*i;
    const unsigned sym=f[0], count=f[2]&0x3fffffffu, h=unsigned(offsets[i]>>32), first=unsigned(offsets[i]);
    // Bit 31 selects a scalar frame and bit 30 a wide frame.
    const unsigned large=(f[2]>>31)|((f[2]>>29)&2);
    const unsigned unwind=count ? 8+16*(h+first) : (large?t.xbytes(large==2?(spills&1):0):0);
    put_word(pdata+12*i+4,f[1]);
    put_word(pdata+12*i+8,unwind);
    fix(prel+30*i,12*i,sym);
    fix(prel+30*i+10,12*i+4,sym);
    fix(prel+30*i+20,12*i+8,t.info);
    if (!count) return;
    prologue(xdata+unwind,true,large);
    put_word(xdata+unwind+12,count);
    auto r=xrel+10*(h+3*first);
    fix(r,unwind+8,t.info+1);
    for (unsigned j=0;j<count;j++) {
        const auto range=frames+stride*t.frames+3*(first+j);
        const unsigned pos=unwind+16+16*j;
        for (unsigned k=0;k<3;k++) {
            put_word(xdata+pos+4*k,range[k]);
            fix(r+10+30*j+10*k,pos+4*k,sym);
        }
    }
}
static bool finish_coff(unsigned n) {
    Tables t{};
    static_assert(sizeof(Tables)==28);
    if (fread(&t,sizeof(t),1,stdin)!=1) return false;
    const unsigned stride=t.frames>>31 ? 3 : 5;
    t.frames&=0x7fffffffu;
    if (!t.text || t.text>0x7fffffff ||
        t.info<n || t.info>n+2*65535 || t.calls>65534 || t.panics>21844 ||
        t.relocs()>65534 || t.frames>n || t.frames>21844 || t.handlers>t.frames ||
        (!t.frames && t.ranges) || t.ranges>21844 || t.xrefs()>65534) return false;
    const unsigned count=2*t.calls+4*t.panics+stride*t.frames+3*t.ranges;
    std::vector<unsigned> req(count);
    if (count && fread(req.data(),4,count,stdin)!=count) return false;
    DeviceBuffer<unsigned> input;
    DeviceBuffer<ScopeOffset> offsets;
    DeviceBuffer<uint8_t> dst,scratch;
    unsigned spills=0;
    const unsigned jobs=1+t.calls+t.panics+t.frames;
    if (count) {
        if (!input.alloc(count+1) || !ok(cudaMemset(input.p+count,0,4)) ||
            !ok(cudaMemcpy(input.p,req.data(),4*count,cudaMemcpyHostToDevice))) return false;
        if (t.frames && (!offsets.alloc(t.frames+1) ||
            !ok(cudaMemset(offsets.p+t.frames,0,sizeof(ScopeOffset))))) return false;
        check_records<<<(jobs+127)/128,128>>>(t,n,stride,input.p,offsets.p,input.p+count);
        if (!ok(cudaGetLastError())) return false;
        if (t.frames) {
            size_t bytes=0;
            ScopeOffset total=0;
            if (!ok(cub::DeviceScan::ExclusiveSum(nullptr,bytes,offsets.p,offsets.p,t.frames+1)) ||
                !scratch.alloc(bytes) ||
                !ok(cub::DeviceScan::ExclusiveSum(scratch.p,bytes,offsets.p,offsets.p,t.frames+1)) ||
                !ok(cudaMemcpy(&total,offsets.p+t.frames,sizeof(total),cudaMemcpyDeviceToHost)) ||
                unsigned(total)!=t.ranges || (total>>32)!=t.handlers) return false;
        }
        if (!ok(cudaMemcpy(&spills,input.p+count,4,cudaMemcpyDeviceToHost)) ||
            (spills&bad_record)) return false;
    }
    if (!dst.alloc(t.size(spills)) || !ok(cudaMemset(dst.p,0,t.size(spills)))) return false;
    coff<<<(jobs+127)/128,128>>>(t,spills,input.p,dst.p,stride,offsets.p);
    std::vector<uint8_t> out(t.size(spills));
    if (!ok(cudaGetLastError()) || !ok(cudaMemcpy(out.data(),dst.p,t.size(spills),cudaMemcpyDeviceToHost))) return false;
    fprintf(stderr,"GPUIR CUDA coff=%u frames=%u scopes=%u\n",t.relocs(),t.frames,t.ranges);
    return fwrite(out.data(),1,out.size(),stdout)==out.size();
}
