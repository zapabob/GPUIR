// Compare a single cooperative launch with the serial executor and with
// one-wave checkpoints. A quiescent task can still receive external events.
static bool scheduler_test(Task* tasks,const Input* data,const std::vector<Event>& edges,
                           const std::vector<Snapshot>& expected) {
    const unsigned n=unsigned(edges.size());
    const size_t words=1+2*n;
    unsigned* storage=nullptr;
    Progress* progress=nullptr;
    Event* routes=nullptr;
    check(cudaMalloc(&storage,2*words*sizeof(unsigned)));
    check(cudaMalloc(&progress,sizeof(Progress)));
    check(cudaMalloc(&routes,n*sizeof(Event)));
    check(cudaMemcpy(routes,edges.data(),n*sizeof(Event),cudaMemcpyHostToDevice));
    Scheduler s{tasks,{{storage,n},{storage+words,n}},routes,progress};
    std::vector<Task> result(n);
    std::vector<unsigned> queues(2*words);
    auto snapshot=[&](unsigned completed) {
        Progress p{};
        check(cudaMemcpy(&p,progress,sizeof(p),cudaMemcpyDeviceToHost));
        check(cudaMemcpy(result.data(),tasks,n*sizeof(Task),cudaMemcpyDeviceToHost));
        check(cudaMemcpy(queues.data(),storage,2*words*sizeof(unsigned),cudaMemcpyDeviceToHost));
        Queue active{queues.data()+(completed%2)*words,n};
        Queue idle{queues.data()+((completed+1)%2)*words,n};
        if(p.waves!=completed || p.queued!=*active.storage || *idle.storage || p.queued>n) return false;
        std::vector<unsigned char> seen(n);
        for(unsigned j=0;j<p.queued;j++){
            unsigned id=active.ids()[j];
            if(id>=n || seen[id]++) return false;
        }
        for(unsigned i=0;i<n;i++){
            const auto& t=result[i];
            const unsigned initial[]={Pending,0,0,0,1,Wake};
            const auto ref=completed ? expected[(completed-1)*n+i].fields : initial;
            const unsigned got[]={t.status,t.value,t.wakes,t.polls,t.scheduled,active.masks()[i]};
            if(bool(seen[i])!=bool(ref[5]) || idle.masks()[i]) return false;
            for(unsigned k=0;k<6;k++) if(got[k]!=ref[k]){
                fprintf(stderr,"checkpoint %u task %u field %u mismatch\n",completed,i,k);
                return false;
            }
        }
        return true;
    };
    if(run(s,data,5,0)!=cudaErrorInvalidValue) return false;
    check(run(s,data,256,1));
    if(!snapshot(5)) return false;
    check(run(s,data,0,1));
    if(!snapshot(0)) return false;
    for(unsigned wave=1;wave<=5;wave++){
        check(run(s,nullptr,1,1));
        if(!snapshot(wave)) return false;
    }
    check(run(s,nullptr,32,1));
    if(!snapshot(5)) return false;
    s.completion=nullptr;
    check(run(s,data,32,4));
    Progress p{};
    check(cudaMemcpy(&p,progress,sizeof(p),cudaMemcpyDeviceToHost));
    if(p.waves!=1 || p.queued) return false;
    seed<<<(n+127)/128,128>>>(s.queues[1]);
    check(cudaGetLastError());
    check(run(s,nullptr,32,4));
    check(cudaMemcpy(&p,progress,sizeof(p),cudaMemcpyDeviceToHost));
    if(p.waves!=2 || p.queued) return false;
    check(cudaMemcpy(result.data(),tasks,n*sizeof(Task),cudaMemcpyDeviceToHost));
    for(const auto& t:result) if(t.status!=Ready) return false;
    check(cudaFree(storage)); check(cudaFree(progress)); check(cudaFree(routes));
    puts("device scheduler passed: 5 waves, split resume and external restart");
    return true;
}
