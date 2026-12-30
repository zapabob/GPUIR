#include "../backend/peer.cuh"
#include "task.cuh"
#include <cstdlib>
#include <cstring>
using namespace gpuir;
using namespace gpuir::peer;
__global__ void begin_batch(Task* tasks,unsigned start_id,unsigned count) {
    unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    if(i>=count) return;
    unsigned id=i+start_id;
    Input x{{id*0x9e3779b9u,(~id)*0x10001u}};
    initialise(tasks[i],x);
    advance(tasks[i],false,true,1);
}
__global__ void finish_batch(Task* tasks,unsigned start_id,unsigned count,unsigned* failed) {
    unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    if(i>=count) return;
    unsigned id=i+start_id, x=id*0x9e3779b9u,y=(~id)*0x10001u;
    unsigned a=(x*17u)^y,b=a*23u+x;
    unsigned expected=(x&3)==0 ? a : (x&3)==1 ? b : (b^(y*9u))+a;
    Task& t=tasks[i];
    advance(t,false,true,1);
    advance(t,false,true,1);
    if(t.status!=Ready || t.value!=expected || t.wakes!=((x&3)?2u:0u) ||
       t.polls!=1u+((x&3)>1?2u:(x&3))) atomicAdd(failed,1u);
}
struct Part {
    Task *local=nullptr,*incoming=nullptr;
    unsigned *failed=nullptr,offset=0,n=0;
    int id=-1;
    ~Part(){
        if(id<0) return;
        cudaSetDevice(id);
        if(local) cudaFree(local);
        if(incoming) cudaFree(incoming);
        if(failed) cudaFree(failed);
    }
};
int main(int argc,char** argv) try {
    if(argc!=2) return 1;
    Mode mode=Mode::automatic;
    if(!strcmp(argv[1],"direct")) mode=Mode::direct;
    else if(!strcmp(argv[1],"nvme")) mode=Mode::nvme;
    else if(strcmp(argv[1],"auto")) return 1;
    const auto directory=_wgetenv(L"GPUIR_NVME_DIR");
    std::wstring dir=directory ? directory : L"";
    int count=0;
    cuda_check(cudaGetDeviceCount(&count));
    if(count!=2) throw std::runtime_error("select two GPUs with CUDA_VISIBLE_DEVICES");
    cudaDeviceProp props[2]{};
    for(int i=0;i<2;i++){
        cuda_check(cudaGetDeviceProperties(&props[i],i));
        printf("device %d %s sm_%d%d direct to %d=%d\n",i,props[i].name,
               props[i].major,props[i].minor,1-i,supported(i,1-i));
    }
    if(mode==Mode::direct && !(supported(0,1) && supported(1,0))){
        fprintf(stderr,"direct P2P unavailable for this pair\n");
        return 3;
    }
    constexpr unsigned total=262147;
    Part part[2];
    const auto split=partition(total,props[0].multiProcessorCount,props[1].multiProcessorCount);
    for(int i=0;i<2;i++){
        auto& p=part[i];
        p.id=i;
        p.offset=split.parts[i].offset;
        p.n=split.parts[i].count;
        cuda_check(cudaSetDevice(i));
        cuda_check(cudaMalloc(&p.local,p.n*sizeof(Task)));
        cuda_check(cudaMalloc(&p.incoming,split.parts[1-i].count*sizeof(Task)));
        cuda_check(cudaMalloc(&p.failed,sizeof(unsigned)));
        cuda_check(cudaMemset(p.failed,0,sizeof(unsigned)));
    }
    for(auto& p:part){
        cuda_check(cudaSetDevice(p.id));
        begin_batch<<<(p.n+127)/128,128>>>(p.local,p.offset,p.n);
        cuda_check(cudaGetLastError());
    }
    for(int i=0;i<2;i++){
        auto& p=part[i];
        auto& dest=part[1-i];
        const auto route=peer::copy(i,p.local,1-i,dest.incoming,p.n*sizeof(Task),mode,dir);
        printf("%d -> %d %u tasks %zu bytes via %s verified\n",i,1-i,p.n,p.n*sizeof(Task),
               route==Mode::direct ? "direct" : "NVMe");
    }
    for(auto& p:part){
        const auto& src=part[1-p.id];
        cuda_check(cudaSetDevice(p.id));
        finish_batch<<<(src.n+127)/128,128>>>(p.incoming,src.offset,src.n,p.failed);
        cuda_check(cudaGetLastError());
    }
    for(auto& p:part){
        cuda_check(cudaSetDevice(p.id));
        unsigned errors=0;
        cuda_check(cudaMemcpy(&errors,p.failed,sizeof(errors),cudaMemcpyDeviceToHost));
        if(errors) throw std::runtime_error("incorrect migrated results");
        // Inject one error after checking the results, in disposable VRAM.
        Check original(p.id,p.incoming,sizeof(Task));
        cuda_check(cudaMemset(p.incoming,0xff,sizeof(Task)));
        try{ original.verify(p.id,p.incoming,sizeof(Task)); return 4; }
        catch(const std::runtime_error& e){
            if(strcmp(e.what(),"peer transfer integrity mismatch")) throw;
        }
    }
    printf("%u migrated tasks passed, integrity errors detected on both devices\n",total);
    return 0;
} catch(const std::exception& e) {
    fprintf(stderr,"%s\n",e.what());
    return 2;
}
