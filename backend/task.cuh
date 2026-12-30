// Each lane owns its frame. Rust fields may overlap across suspension points.
template<unsigned N> __device__ unsigned load(const unsigned char* p) {
    unsigned v=0;
    for(unsigned j=0;j<N;j++) v|=unsigned(p[j])<<(8*j);
    return v;
}
template<unsigned N> __device__ void store(unsigned char* p,unsigned v) {
    for(unsigned j=0;j<N;j++) p[j]=static_cast<unsigned char>(v>>(8*j));
}
enum Status : unsigned { Ready, Pending, Invalid, Cancelled };
__device__ unsigned construct(unsigned char*, Input);
__device__ unsigned resume(unsigned char*, unsigned&);
__global__ void start(Task* tasks,const Input* inputs,unsigned count) {
    const unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    if(i>=count) return;
    Task& t=tasks[i];
    t={};
    t.status=construct(t.frame,inputs[i]) ? Invalid : Pending;
}
__global__ void step(Task* tasks,const unsigned char* cancel,unsigned count) {
    const unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    if(i>=count || tasks[i].status!=Pending) return;
    Task& t=tasks[i];
    if(cancel && cancel[i]) {t.status=Cancelled;return;}
    t.status=resume(t.frame,t.value);
}
