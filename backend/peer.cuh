#pragma once
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <winioctl.h>
#include <cuda_runtime.h>
#include <cstdint>
#include <cstdio>
#include <stdexcept>
#include <string>

namespace gpuir::peer {
enum class Mode { automatic, direct, nvme };
inline void cuda_check(cudaError_t e) {
    if(e!=cudaSuccess) throw std::runtime_error(cudaGetErrorString(e));
}
inline void io_check(bool ok,const char* op) {
    if(!ok) throw std::runtime_error(std::string(op)+" Win32 error "+std::to_string(GetLastError()));
}
struct Handle {
    HANDLE h=INVALID_HANDLE_VALUE;
    Handle()=default;
    Handle(const Handle&)=delete;
    ~Handle(){ if(h!=INVALID_HANDLE_VALUE) CloseHandle(h); }
};
// Resolve the opened file rather than trusting the drive in the supplied path.
inline void require_nvme(HANDLE file) {
    wchar_t path[1024];
    DWORD n=GetFinalPathNameByHandleW(file,path,1024,FILE_NAME_NORMALIZED|VOLUME_NAME_DOS);
    if(n<7 || n>=1024 || path[5]!=L':') throw std::runtime_error("expected a local drive");
    wchar_t volume[]=L"\\\\.\\X:";
    volume[4]=path[4];
    Handle disk;
    disk.h=CreateFileW(volume,0,FILE_SHARE_READ|FILE_SHARE_WRITE,nullptr,OPEN_EXISTING,0,nullptr);
    io_check(disk.h!=INVALID_HANDLE_VALUE,"open volume");
    STORAGE_PROPERTY_QUERY q{};
    q.PropertyId=StorageDeviceProperty;
    q.QueryType=PropertyStandardQuery;
    alignas(STORAGE_DEVICE_DESCRIPTOR) unsigned char reply[4096]={};
    DWORD got=0;
    io_check(DeviceIoControl(disk.h,IOCTL_STORAGE_QUERY_PROPERTY,&q,sizeof(q),
                            reply,sizeof(reply),&got,nullptr)!=0,"query storage");
    if(got<sizeof(STORAGE_DEVICE_DESCRIPTOR) ||
       reinterpret_cast<STORAGE_DEVICE_DESCRIPTOR*>(reply)->BusType!=BusTypeNvme)
        throw std::runtime_error("transfer directory is not on NVMe");
}
struct Scratch {
    static constexpr DWORD chunk=65536;
    Handle file;
    unsigned char* buf=nullptr;
    explicit Scratch(const std::wstring& dir) {
        const auto path=dir+L"\\gpuir-"+std::to_wstring(GetCurrentProcessId())+L"-"+
            std::to_wstring(GetCurrentThreadId())+L".transfer";
        file.h=CreateFileW(path.c_str(),GENERIC_READ|GENERIC_WRITE,0,nullptr,CREATE_NEW,
            FILE_FLAG_NO_BUFFERING|FILE_FLAG_WRITE_THROUGH|FILE_FLAG_DELETE_ON_CLOSE,nullptr);
        io_check(file.h!=INVALID_HANDLE_VALUE,"create scratch");
        require_nvme(file.h);
        buf=static_cast<unsigned char*>(VirtualAlloc(nullptr,chunk,MEM_RESERVE|MEM_COMMIT,PAGE_READWRITE));
        io_check(buf!=nullptr,"allocate transfer window");
    }
    ~Scratch(){if(buf) VirtualFree(buf,0,MEM_RELEASE);}
    void transfer(int from,const unsigned char* src,int to,unsigned char* dst,size_t bytes) {
        // One aligned pageable window. The complete payload crosses the file
        // boundary before any destination writes, including the padded tail.
        for(unsigned pass=0;pass<2;pass++){
            cuda_check(cudaSetDevice(pass ? to : from));
            io_check(SetFilePointerEx(file.h,{},nullptr,FILE_BEGIN)!=0,"seek");
            for(size_t pos=0;pos<bytes;){
                const DWORD len=DWORD(bytes-pos<chunk ? bytes-pos : chunk);
                DWORD done=0;
                SecureZeroMemory(buf,chunk);
                if(!pass){
                    cuda_check(cudaMemcpy(buf,src+pos,len,cudaMemcpyDeviceToHost));
                    io_check(WriteFile(file.h,buf,chunk,&done,nullptr) && done==chunk,"write scratch");
                }else{
                    io_check(ReadFile(file.h,buf,chunk,&done,nullptr) && done==chunk,"read scratch");
                    cuda_check(cudaMemcpy(dst+pos,buf,len,cudaMemcpyHostToDevice));
                }
                pos+=len;
            }
        }
    }
};
inline bool supported(int from,int to) {
    int access=0;
    cuda_check(cudaDeviceCanAccessPeer(&access,to,from));
    return access!=0;
}
// Order-sensitive per-stripe checks for accidental corruption. Compute both
// ends in VRAM and transfer only the small summaries to the host.
__global__ void digest(const unsigned char* p,size_t bytes,unsigned* sums){
    unsigned i=threadIdx.x;
    unsigned v=2166136261u;
    for(size_t k=i;k<bytes;k+=blockDim.x) v=(v^p[k])*16777619u;
    sums[i]=v;
}
struct Check {
    unsigned values[256];
    Check(int device,const void* p,size_t bytes){
        cuda_check(cudaSetDevice(device));
        unsigned* tmp=nullptr;
        cuda_check(cudaMalloc(&tmp,sizeof(values)));
        struct Release{unsigned* p; ~Release(){cudaFree(p);}} release{tmp};
        digest<<<1,256>>>(static_cast<const unsigned char*>(p),bytes,tmp);
        cuda_check(cudaGetLastError());
        cuda_check(cudaMemcpy(values,tmp,sizeof(values),cudaMemcpyDeviceToHost));
    }
    void verify(int device,const void* p,size_t bytes) const {
        Check result(device,p,bytes);
        for(int i=0;i<256;i++) if(values[i]!=result.values[i])
            throw std::runtime_error("peer transfer integrity mismatch");
    }
};
// A weighted, contiguous partition keeps indices stable across devices.
// SM count is a starting estimate. Consumers may pass measured weights.
struct Slice {unsigned offset,count;};
struct Split { Slice parts[2]; };
inline Split partition(unsigned n,unsigned weight0,unsigned weight1) {
    if(n<2 || !weight0 || !weight1) throw std::invalid_argument("invalid pair weights");
    unsigned a=unsigned(uint64_t(n)*weight0/(uint64_t(weight0)+weight1));
    if(!a) a=1;
    return {{{0,a},{a,n-a}}};
}
// Blocking hand-off between owners. Never silently downgrade a direct request.
inline Mode copy(int from,const void* src,int to,void* dst,size_t bytes,
                 Mode mode,const std::wstring& dir) {
    if(from==to || !src || !dst || !bytes) throw std::invalid_argument("invalid peer transfer");
    int previous=0;
    cuda_check(cudaGetDevice(&previous));
    struct Restore {int id; ~Restore(){cudaSetDevice(id);}} restore{previous};
    const bool direct=mode!=Mode::nvme && supported(from,to);
    if(mode==Mode::direct && !direct) throw std::runtime_error("direct P2P unavailable");
    cuda_check(cudaSetDevice(from)); cuda_check(cudaDeviceSynchronize());
    cuda_check(cudaSetDevice(to)); cuda_check(cudaDeviceSynchronize());
    const Check before(from,src,bytes);
    cuda_check(cudaSetDevice(to));
    if(direct){
        auto e=cudaDeviceEnablePeerAccess(from,0);
        if(e==cudaErrorPeerAccessAlreadyEnabled) cudaGetLastError();
        else cuda_check(e);
        struct Disable {int id; bool own; ~Disable(){if(own) cudaDeviceDisablePeerAccess(id);}} disable{from,e==cudaSuccess};
        cuda_check(cudaMemcpyPeerAsync(dst,to,src,from,bytes));
        cuda_check(cudaDeviceSynchronize());
        before.verify(to,dst,bytes);
        return Mode::direct;
    }
    if(dir.empty()) throw std::runtime_error("GPUIR_NVME_DIR required");
    Scratch scratch(dir);
    scratch.transfer(from,static_cast<const unsigned char*>(src),to,static_cast<unsigned char*>(dst),bytes);
    cuda_check(cudaDeviceSynchronize());
    before.verify(to,dst,bytes);
    return Mode::nvme;
}
}
