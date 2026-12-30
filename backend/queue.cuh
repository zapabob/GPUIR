// A queue has 1 + 2*capacity zero-initialised unsigned words. The first word
// counts entries, then come the dense indices and one event mask per task.
// Producers may run concurrently. A stream dependency must separate them
// from consumers because the index is published after the count increases.
enum EventBits : unsigned { Wake=1, Cancel=2 };
struct Event { unsigned task,bits; };
struct Queue {
    unsigned* storage;
    unsigned capacity;
    __host__ __device__ unsigned* ids() const { return storage+1; }
    __host__ __device__ unsigned* masks() const { return ids()+capacity; }
    __device__ void post(Event e) const {
        if(e.task>=capacity || !e.bits || (e.bits&~(Wake|Cancel))) return;
        // Only the first producer reserves an entry. Subsequent posts can
        // still add cancellation, even when the entire queue is occupied.
        if(!atomicOr(masks()+e.task,e.bits))
            ids()[atomicAdd(storage,1u)]=e.task;
    }
};
__global__ void seed(Queue q) {
    const unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    if(i<q.capacity) q.post({i,Wake});
}
__global__ void post_events(Queue q,const Event* events,unsigned count) {
    const unsigned i=blockIdx.x*blockDim.x+threadIdx.x;
    if(i<count) q.post(events[i]);
}
// A terminal task sends its optional completion event once. Even a self-edge
// is safe: a stale event cannot poll or propagate from a terminal task.
__device__ void poll_wave(Task* tasks,Queue current,Queue next,
                        const Event* completion,unsigned budget) {
    const unsigned count=*current.storage;
    for(unsigned j=blockIdx.x*blockDim.x+threadIdx.x;j<count;j+=gridDim.x*blockDim.x) {
        const unsigned id=current.ids()[j];
        const unsigned bits=current.masks()[id];
        current.masks()[id]=0;
        Task& t=tasks[id];
        if(t.status!=Pending) continue;
        advance(t,(bits&Cancel)!=0,(bits&Wake)!=0,budget);
        if(t.status==Pending) {
            if(t.scheduled) next.post({id,Wake});
        } else if(completion && (t.status==Ready || t.status==Cancelled)) {
            next.post(completion[id]);
        }
    }
}
__global__ void consume(Task* tasks,Queue current,Queue next,
                        const Event* completion,unsigned budget) {
    poll_wave(tasks,current,next,completion,budget);
}

inline bool valid_queues(Queue current,Queue next) {
    if(!current.storage || !next.storage || current.capacity!=next.capacity ||
       !current.capacity || current.capacity>0x7fffffffu) return false;
    const auto a=reinterpret_cast<std::uintptr_t>(current.storage);
    const auto b=reinterpret_cast<std::uintptr_t>(next.storage);
    return (a>b ? a-b : b-a)>=(1ull+2ull*current.capacity)*sizeof(unsigned);
}
// Queue storage must be disjoint. Enqueue the next wave on this same stream
// with the two queues exchanged. No host readback of the count is needed.
inline cudaError_t dispatch(Task* tasks,Queue current,Queue next,const Event* completion,
                            unsigned budget,cudaStream_t stream=nullptr) {
    if(!tasks || !valid_queues(current,next)) return cudaErrorInvalidValue;
    unsigned blocks=(current.capacity+127)/128;
    consume<<<blocks<128 ? blocks : 128,128,0,stream>>>(tasks,current,next,completion,budget);
    const auto err=cudaGetLastError();
    if(err!=cudaSuccess) return err;
    return cudaMemsetAsync(current.storage,0,sizeof(unsigned),stream);
}
