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
__device__ unsigned resume(unsigned char*, unsigned&, unsigned&);
__device__ void initialise(Task& t,const Input& input) {
    t={};
    t.scheduled=1;
    t.status=construct(t.frame,input) ? Invalid : Pending;
}
__global__ void start(Task* tasks,const Input* inputs,unsigned count) {
    const unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    if(i<count) initialise(tasks[i],inputs[i]);
}
// Only the lane that owns a task can change its frame or wake count.
// External masks are snapshots for this launch, not concurrent mailboxes.
__device__ void advance(Task& t,bool cancel,bool notify,unsigned budget) {
    if(t.status!=Pending) return;
    if(cancel) {t.status=Cancelled;t.scheduled=0;return;}
    if(notify) t.scheduled=1;
    for(unsigned j=0;j<budget && t.scheduled;j++){
        const unsigned before=t.wakes;
        ++t.polls;
        t.status=resume(t.frame,t.value,t.wakes);
        t.scheduled=t.status==Pending && t.wakes!=before;
    }
}
__global__ void step(Task* tasks,const unsigned char* cancel,unsigned count) {
    const unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    if(i<count) advance(tasks[i],cancel && cancel[i],true,1);
}
__global__ void drive(Task* tasks,const unsigned char* cancel,const unsigned char* notify,
                      unsigned count,unsigned budget) {
    const unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    if(i<count) advance(tasks[i],cancel && cancel[i],notify && notify[i],budget);
}
