#include "task.cuh"
#include <cstdio>
#include <cstdlib>
#include <vector>
using namespace gpuir;

static void check(cudaError_t e) {
    if (e!=cudaSuccess) {
        fprintf(stderr,"%s\n",cudaGetErrorString(e));
        std::exit(2);
    }
}
struct Row { Input input; unsigned cancel,notify; unsigned trace[4][5][5]; };
static_assert(sizeof(Row)==416);
struct Snapshot { unsigned fields[6]; };
static bool linked(unsigned pass,Task* states,const Input* data,const std::vector<Event>& edges,
                   const std::vector<Snapshot>& expected) {
    const unsigned n=unsigned(edges.size()), blocks=(n+127)/128;
    const size_t words=1+2*n;
    constexpr unsigned rounds=6;
    unsigned* storage=nullptr;
    Event* routes=nullptr;
    Event* extra=nullptr;
    Task* history=nullptr;
    check(cudaMalloc(&routes,n*sizeof(Event)));
    check(cudaMemcpy(routes,edges.data(),n*sizeof(Event),cudaMemcpyHostToDevice));
    // Add duplicate events to an already full queue, plus invalid indices
    // and event masks. None may allocate another entry or change a task.
    const Event probes[]={{1,Wake},{1,Wake},{n,Cancel},{~0u,Cancel},{2,6},{3,0}};
    check(cudaMalloc(&extra,sizeof(probes)));
    check(cudaMemcpy(extra,probes,sizeof(probes),cudaMemcpyHostToDevice));
    check(cudaMalloc(&storage,(rounds+2)*words*sizeof(unsigned)));
    check(cudaMalloc(&history,rounds*n*sizeof(Task)));
    Queue queues[]={{storage,n},{storage+words,n}};
    std::vector<Event> external(n);
    for(unsigned i=0;i<n;i++) external[i]={i/8*8+6+(i%2),Wake};
    Event* messages=nullptr;
    check(cudaMalloc(&messages,n*sizeof(Event)));
    check(cudaMemcpy(messages,external.data(),n*sizeof(Event),cudaMemcpyHostToDevice));
    cudaStream_t producer,stream;
    cudaEvent_t available,posted;
    check(cudaEventCreateWithFlags(&available,cudaEventDisableTiming));
    check(cudaEventCreateWithFlags(&posted,cudaEventDisableTiming));
    check(cudaStreamCreateWithFlags(&producer,cudaStreamNonBlocking));
    check(cudaStreamCreateWithFlags(&stream,cudaStreamNonBlocking));
    check(cudaMemsetAsync(storage,0,2*words*sizeof(unsigned),stream));
    start<<<blocks,128,0,stream>>>(states,data,n);
    check(cudaGetLastError());
    seed<<<blocks,128,0,stream>>>(queues[0]);
    check(cudaGetLastError());
    post_events<<<1,32,0,stream>>>(queues[0],extra,unsigned(sizeof(probes)/sizeof(Event)));
    check(cudaGetLastError());
    if(dispatch(states,queues[0],queues[0],routes,1,stream)!=cudaErrorInvalidValue) return false;
    if(dispatch(states,queues[0],{storage+1,n},routes,1,stream)!=cudaErrorInvalidValue) return false;
    for(unsigned r=0;r<rounds;r++){
        const auto next=queues[(r+1)%2];
        auto send=[&](){
            post_events<<<blocks,128,0,producer>>>(next,messages,n);
            check(cudaGetLastError());
            check(cudaEventRecord(posted,producer));
        };
        if(r==1){
            // Queue 0 is reusable after its last consumer clears it.
            check(cudaEventRecord(available,stream));
            check(cudaStreamWaitEvent(producer,available));
            if(pass%2==0) send();
        }
        check(dispatch(states,queues[r%2],next,routes,1,stream));
        if(r==1){
            if(pass%2!=0) send();
            check(cudaStreamWaitEvent(stream,posted));
        }
        // Keep the entire trace on the device until the chain ends.
        check(cudaMemcpyAsync(history+r*n,states,n*sizeof(Task),cudaMemcpyDeviceToDevice,stream));
        check(cudaMemcpyAsync(storage+(r+2)*words,next.storage,words*sizeof(unsigned),
                              cudaMemcpyDeviceToDevice,stream));
    }
    check(cudaStreamSynchronize(stream));
    check(cudaEventDestroy(available)); check(cudaEventDestroy(posted));
    check(cudaStreamDestroy(producer)); check(cudaStreamDestroy(stream));
    check(cudaFree(messages));
    std::vector<unsigned> trace(rounds*words);
    std::vector<Task> results(rounds*n);
    check(cudaMemcpy(trace.data(),storage+2*words,trace.size()*sizeof(unsigned),cudaMemcpyDeviceToHost));
    check(cudaMemcpy(results.data(),history,results.size()*sizeof(Task),cudaMemcpyDeviceToHost));
    check(cudaFree(storage)); check(cudaFree(routes)); check(cudaFree(extra)); check(cudaFree(history));
    for(unsigned r=0;r<rounds;r++){
        const Queue q{trace.data()+r*words,n};
        const unsigned count=*q.storage;
        if(count>n) return false;
        std::vector<unsigned char> seen(n);
        for(unsigned j=0;j<count;j++){
            const unsigned id=q.ids()[j];
            if(id>=n || seen[id]++) return false;
        }
        for(unsigned i=0;i<n;i++){
            const auto& t=results[r*n+i];
            const unsigned* ref=expected[r*n+i].fields;
            const unsigned got[]={t.status,t.value,t.wakes,t.polls,t.scheduled,q.masks()[i]};
            if(bool(seen[i])!=bool(ref[5])) return false;
            for(unsigned k=0;k<6;k++) if(got[k]!=ref[k]){
                fprintf(stderr,"linked round %u task %u field %u got %u expected %u\n",
                        r,i,k,got[k],ref[k]);
                return false;
            }
        }
        if(!pass) printf("round %u queued %u\n",r,count);
    }
    return true;
}
#include "scheduler_test.cuh"
int main(int argc,char** argv) {
    if (argc!=2) return 1;
    constexpr unsigned n=65539, blocks=(n+127)/128;
    std::vector<Row> rows(n);
    std::vector<Event> edges(n);
    std::vector<Snapshot> expected_links(6*n);
    std::vector<Snapshot> autonomous(6*n);
    FILE* f=nullptr;
    if (fopen_s(&f,argv[1],"rb") || fread(rows.data(),sizeof(Row),n,f)!=n ||
        fread(edges.data(),sizeof(Event),n,f)!=n ||
        fread(expected_links.data(),sizeof(Snapshot),6*n,f)!=6*n ||
        fread(autonomous.data(),sizeof(Snapshot),6*n,f)!=6*n || fgetc(f)!=EOF) return 1;
    fclose(f);
    cudaDeviceProp dev{};
    check(cudaGetDeviceProperties(&dev,0));
    std::vector<Input> inputs(n);
    std::vector<Task> tasks(n);
    std::vector<unsigned char> mask(n), wake(n);
    for(unsigned i=0;i<n;i++) inputs[i]=rows[i].input;
    Task* states=nullptr;
    Input* data=nullptr;
    unsigned char *cancel=nullptr,*notify=nullptr;
    check(cudaMalloc(&states,n*sizeof(Task)));
    check(cudaMalloc(&data,n*sizeof(Input)));
    check(cudaMalloc(&cancel,n));
    check(cudaMemcpy(data,inputs.data(),n*sizeof(Input),cudaMemcpyHostToDevice));
    check(cudaMalloc(&notify,n));
    for(unsigned mode=0;mode<4;mode++){
        start<<<blocks,128>>>(states,data,n);
        check(cudaGetLastError());
        for(unsigned round=0;round<5;round++) {
            for(unsigned i=0;i<n;i++) mask[i]=rows[i].cancel==round;
            check(cudaMemcpy(cancel,mask.data(),n,cudaMemcpyHostToDevice));
            if(!mode) step<<<blocks,128>>>(states,cancel,n);
            else {
                for(unsigned i=0;i<n;i++) wake[i]=rows[i].notify==round;
                check(cudaMemcpy(notify,wake.data(),n,cudaMemcpyHostToDevice));
                const unsigned budget=mode==1 ? 1 : mode==3 && round==0 ? 0 : 4;
                drive<<<blocks,128>>>(states,cancel,notify,n,budget);
            }
            check(cudaGetLastError());
            check(cudaMemcpy(tasks.data(),states,n*sizeof(Task),cudaMemcpyDeviceToHost));
            for(unsigned i=0;i<n;i++){
                const auto& t=tasks[i];
                const unsigned* expected=rows[i].trace[mode][round];
                const unsigned got[]={t.status,t.value,t.wakes,t.polls,t.scheduled};
                for(unsigned k=0;k<5;k++) if(got[k]!=expected[k]){
                    fprintf(stderr,"mode %u round %u task %u field %u got %u expected %u\n",
                            mode,round,i,k,got[k],expected[k]);
                    return 3;
                }
            }
        }
    }
    printf("%s sm_%d%d matched %u tasks across four scheduling modes and five rounds\n",dev.name,dev.major,dev.minor,n);
    for(unsigned pass=0;pass<8;pass++)
        if(!linked(pass,states,data,edges,expected_links)) return 4;
    if(!scheduler_test(states,data,edges,autonomous)) return 5;
    check(cudaFree(notify));
    check(cudaFree(cancel)); check(cudaFree(data)); check(cudaFree(states));
    puts("linked queues passed on eight runs with two streams");
}
