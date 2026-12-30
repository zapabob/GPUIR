// The parity of the completed wave count identifies the next input queue.
// Empty means quiescent: tasks can still be waiting for an external event.
struct Progress {
    unsigned long long waves;
    unsigned queued;
};
struct Scheduler {
    Task* tasks;
    Queue queues[2];
    const Event* completion;
    Progress* progress;
};

// A non-null input starts a fresh batch. A null input resumes the device
// checkpoint, including any notifications posted since the previous launch.
__global__ void run_waves(Scheduler s,const Input* input,unsigned limit,unsigned budget) {
    auto grid=cooperative_groups::this_grid();
    const unsigned tid=blockIdx.x*blockDim.x+threadIdx.x;
    const unsigned n=s.queues[0].capacity;
    unsigned long long waves=input ? 0 : s.progress->waves;
    if(input) {
        for(unsigned i=tid;i<n;i+=gridDim.x*blockDim.x) {
            initialise(s.tasks[i],input[i]);
            s.queues[0].ids()[i]=i;
            s.queues[0].masks()[i]=Wake;
            s.queues[1].masks()[i]=0;
        }
        if(!tid) {
            *s.queues[0].storage=n;
            *s.queues[1].storage=0;
        }
    }
    grid.sync();
    for(unsigned r=0;r<limit;r++) {
        const Queue current=s.queues[waves&1];
        if(!*current.storage) break;
        poll_wave(s.tasks,current,s.queues[(waves+1)&1],s.completion,budget);
        // No block may recycle the input queue before the last reader, or
        // consume the output queue while another block is still posting.
        grid.sync();
        if(!tid) *current.storage=0;
        grid.sync();
        ++waves;
    }
    if(!tid) *s.progress={waves,*s.queues[waves&1].storage};
}

inline cudaError_t run(Scheduler s,const Input* input,unsigned limit,unsigned budget,
                       cudaStream_t stream=nullptr) {
    if(!s.tasks || !s.progress || !valid_queues(s.queues[0],s.queues[1]) || !budget)
        return cudaErrorInvalidValue;
    int device=0,cooperative=0,sm=0,resident=0;
    auto err=cudaGetDevice(&device);
    if(err!=cudaSuccess) return err;
    err=cudaDeviceGetAttribute(&cooperative,cudaDevAttrCooperativeLaunch,device);
    if(err!=cudaSuccess) return err;
    if(!cooperative) return cudaErrorNotSupported;
    err=cudaDeviceGetAttribute(&sm,cudaDevAttrMultiProcessorCount,device);
    if(err!=cudaSuccess) return err;
    constexpr unsigned threads=128;
    err=cudaOccupancyMaxActiveBlocksPerMultiprocessor(&resident,run_waves,threads,0);
    if(err!=cudaSuccess) return err;
    const unsigned max_blocks=sm*resident;
    if(!max_blocks) return cudaErrorLaunchOutOfResources;
    const unsigned needed=(s.queues[0].capacity+threads-1)/threads;
    const unsigned blocks=needed<max_blocks ? needed : max_blocks;
    void* args[]={&s,&input,&limit,&budget};
    return cudaLaunchCooperativeKernel(run_waves,dim3(blocks),dim3(threads),args,0,stream);
}
